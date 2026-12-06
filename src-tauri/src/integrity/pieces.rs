//! Verificación exacta de un torrent en disco: cada pieza se vuelve a leer y su SHA-1
//! se compara con el del `.torrent`. Es la prueba definitiva de que el archivo es
//! idéntico, byte a byte, al que se publicó.
//!
//! Un hilo lee en orden (lectura secuencial: lo que mejor lleva un disco duro) y varios
//! calculan los hashes en paralelo, con una cola corta entre ambos para no llenar la memoria.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};

use crypto_hash::{digest, Algorithm};

pub const CANCELLED: &str = "Cancelado";

#[derive(Debug, Clone)]
pub enum PieceSource {
    Disk(PathBuf),
    /// Archivo de relleno (BEP 47): no está en disco y son ceros.
    Zeros,
    /// No está en disco: sus piezas no se pueden comprobar.
    Missing,
}

#[derive(Debug, Clone)]
pub struct PieceFile {
    pub name: String,
    /// Posición del archivo dentro del flujo continuo del torrent.
    pub offset: u64,
    pub len: u64,
    pub source: PieceSource,
}

#[derive(Debug, Clone)]
pub struct PieceLayout {
    pub piece_len: u64,
    pub total_len: u64,
    pub hashes: Vec<[u8; 20]>,
    /// Ordenados por `offset`.
    pub files: Vec<PieceFile>,
}

impl PieceLayout {
    fn piece_range(&self, piece: u32) -> (u64, u64) {
        let start = piece as u64 * self.piece_len;
        (start, (start + self.piece_len).min(self.total_len))
    }

    /// Índices de los archivos que tocan `[start, end)`.
    fn files_in(&self, start: u64, end: u64) -> impl Iterator<Item = usize> + '_ {
        let first = self.files.partition_point(|f| f.offset + f.len <= start);
        (first..self.files.len())
            .take_while(move |i| self.files[*i].offset < end)
            .filter(move |i| self.files[*i].len > 0)
    }

    /// Piezas que tocan los archivos indicados.
    pub fn pieces_of_files(&self, files: &[usize]) -> Vec<u32> {
        let mut pieces = Vec::new();
        for &i in files {
            let Some(file) = self.files.get(i) else {
                continue;
            };
            if file.len == 0 || self.piece_len == 0 {
                continue;
            }
            let first = (file.offset / self.piece_len) as u32;
            let last = ((file.offset + file.len - 1) / self.piece_len) as u32;
            pieces.extend(first..=last);
        }
        pieces.sort_unstable();
        pieces.dedup();
        pieces.retain(|p| (*p as usize) < self.hashes.len());
        pieces
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PieceCheck {
    pub checked: u32,
    pub bad: Vec<u32>,
    /// Piezas que no se pudieron comprobar (parte en un archivo que no está).
    pub unverifiable: u32,
    /// Archivos con piezas malas y cuántas.
    pub bad_files: Vec<(String, u32)>,
    pub bytes: u64,
}

enum PieceRead {
    Data(Vec<u8>),
    Missing,
    Broken,
}

/// Abre cada archivo una vez y lo reutiliza mientras se lee en orden.
struct Handles {
    open: HashMap<usize, File>,
}

impl Handles {
    fn read_piece(&mut self, layout: &PieceLayout, start: u64, end: u64) -> PieceRead {
        let mut buf = vec![0u8; (end - start) as usize];
        for i in layout.files_in(start, end) {
            let file = &layout.files[i];
            let from = start.max(file.offset);
            let to = end.min(file.offset + file.len);
            let dst = &mut buf[(from - start) as usize..(to - start) as usize];
            match &file.source {
                PieceSource::Zeros => dst.fill(0),
                PieceSource::Missing => return PieceRead::Missing,
                PieceSource::Disk(path) => {
                    if !self.open.contains_key(&i) {
                        if self.open.len() > 8 {
                            self.open.clear();
                        }
                        match File::open(path) {
                            Ok(f) => {
                                self.open.insert(i, f);
                            }
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                                return PieceRead::Missing
                            }
                            Err(_) => return PieceRead::Broken,
                        }
                    }
                    let handle = self.open.get_mut(&i).expect("abierto arriba");
                    let ok = handle.seek(SeekFrom::Start(from - file.offset)).is_ok()
                        && handle.read_exact(dst).is_ok();
                    if !ok {
                        // Más corto de lo debido o ilegible: la pieza no puede estar bien.
                        return PieceRead::Broken;
                    }
                }
            }
        }
        PieceRead::Data(buf)
    }
}

fn hash_workers() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get() / 2)
        .unwrap_or(2)
        .clamp(1, 4)
}

/// Comprueba `pieces` (ordenadas). `progress(hechos, total)` en bytes.
pub fn check_pieces(
    layout: &PieceLayout,
    pieces: &[u32],
    cancelled: &AtomicBool,
    progress: &(dyn Fn(u64, u64) + Sync),
) -> Result<PieceCheck, String> {
    let total_bytes: u64 = pieces
        .iter()
        .map(|p| {
            let (s, e) = layout.piece_range(*p);
            e - s
        })
        .sum();
    let workers = hash_workers();
    let (work_tx, work_rx) = mpsc::sync_channel::<(u32, Vec<u8>)>(workers * 2);
    let work_rx = Arc::new(Mutex::new(work_rx));
    let (done_tx, done_rx) = mpsc::channel::<(u32, bool)>();

    let mut result = PieceCheck::default();
    let mut bad: Vec<u32> = Vec::new();
    std::thread::scope(|scope| -> Result<(), String> {
        for _ in 0..workers {
            let rx = Arc::clone(&work_rx);
            let tx = done_tx.clone();
            let hashes = &layout.hashes;
            scope.spawn(move || loop {
                let job = rx.lock().ok().and_then(|rx| rx.recv().ok());
                let Some((piece, data)) = job else {
                    break;
                };
                let sum = digest(Algorithm::SHA1, &data);
                let ok = hashes
                    .get(piece as usize)
                    .is_some_and(|expected| expected[..] == sum[..]);
                let _ = tx.send((piece, ok));
            });
        }
        drop(done_tx);

        let mut handles = Handles {
            open: HashMap::new(),
        };
        let mut done_bytes = 0u64;
        let mut last_report = 0u64;
        for &piece in pieces {
            if cancelled.load(Ordering::SeqCst) {
                drop(work_tx);
                return Err(CANCELLED.into());
            }
            let (start, end) = layout.piece_range(piece);
            match handles.read_piece(layout, start, end) {
                PieceRead::Data(data) => {
                    if work_tx.send((piece, data)).is_err() {
                        return Err(tr!(
                            "Los hilos de comprobación se cerraron",
                            "The checking threads shut down"
                        ));
                    }
                }
                PieceRead::Missing => result.unverifiable += 1,
                PieceRead::Broken => {
                    result.checked += 1;
                    bad.push(piece);
                }
            }
            done_bytes += end - start;
            if done_bytes - last_report >= 32 << 20 {
                last_report = done_bytes;
                progress(done_bytes, total_bytes);
            }
        }
        drop(work_tx);
        Ok(())
    })?;
    for (piece, ok) in done_rx.iter() {
        result.checked += 1;
        if !ok {
            bad.push(piece);
        }
    }
    progress(total_bytes, total_bytes);
    bad.sort_unstable();
    let mut per_file: Vec<(String, u32)> = Vec::new();
    for &piece in &bad {
        let (start, end) = layout.piece_range(piece);
        for i in layout.files_in(start, end) {
            let file = &layout.files[i];
            if matches!(file.source, PieceSource::Zeros) {
                continue;
            }
            match per_file.iter_mut().find(|(name, _)| *name == file.name) {
                Some(entry) => entry.1 += 1,
                None => per_file.push((file.name.clone(), 1)),
            }
        }
    }
    result.bad = bad;
    result.bad_files = per_file;
    result.bytes = total_bytes;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha1(data: &[u8]) -> [u8; 20] {
        let sum = digest(Algorithm::SHA1, data);
        let mut out = [0u8; 20];
        out.copy_from_slice(&sum);
        out
    }

    /// Dos archivos de 10 y 7 bytes con piezas de 4: la pieza 2 cruza la frontera.
    fn setup() -> (PathBuf, PieceLayout) {
        let dir = std::env::temp_dir().join(format!("godconv-pieces-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let a: Vec<u8> = (0u8..10).collect();
        let b: Vec<u8> = (100u8..107).collect();
        std::fs::write(dir.join("a.mkv"), &a).unwrap();
        std::fs::write(dir.join("b.srt"), &b).unwrap();
        let stream: Vec<u8> = a.iter().chain(b.iter()).copied().collect();
        let hashes = stream.chunks(4).map(sha1).collect();
        let layout = PieceLayout {
            piece_len: 4,
            total_len: stream.len() as u64,
            hashes,
            files: vec![
                PieceFile {
                    name: "a.mkv".into(),
                    offset: 0,
                    len: 10,
                    source: PieceSource::Disk(dir.join("a.mkv")),
                },
                PieceFile {
                    name: "b.srt".into(),
                    offset: 10,
                    len: 7,
                    source: PieceSource::Disk(dir.join("b.srt")),
                },
            ],
        };
        (dir, layout)
    }

    fn run(layout: &PieceLayout, pieces: &[u32]) -> PieceCheck {
        check_pieces(layout, pieces, &AtomicBool::new(false), &|_, _| {}).unwrap()
    }

    #[test]
    fn intact_files_pass_every_piece() {
        let (dir, layout) = setup();
        let all: Vec<u32> = (0..5).collect();
        let check = run(&layout, &all);
        assert_eq!(check.checked, 5);
        assert!(check.bad.is_empty());
        assert_eq!(layout.pieces_of_files(&[1]), vec![2, 3, 4]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_flipped_byte_marks_its_piece_and_file() {
        let (dir, layout) = setup();
        let mut a = std::fs::read(dir.join("a.mkv")).unwrap();
        a[5] ^= 0xFF;
        std::fs::write(dir.join("a.mkv"), &a).unwrap();
        let check = run(&layout, &(0..5).collect::<Vec<_>>());
        assert_eq!(check.bad, vec![1]);
        assert_eq!(check.bad_files, vec![("a.mkv".to_string(), 1)]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn truncated_and_missing_files_are_told_apart() {
        let (dir, mut layout) = setup();
        std::fs::write(dir.join("b.srt"), [100u8, 101]).unwrap();
        let check = run(&layout, &(0..5).collect::<Vec<_>>());
        assert_eq!(check.bad, vec![3, 4]);

        layout.files[1].source = PieceSource::Missing;
        let check = run(&layout, &[0, 1, 2]);
        assert_eq!(check.unverifiable, 1);
        assert!(check.bad.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
