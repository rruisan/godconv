//! Quita del directorio visible los archivos de un torrent que no están seleccionados.
//!
//! librqbit crea toda la carpeta al abrir el torrent y no acepta otro almacenamiento
//! si la sesión se persiste. Los no elegidos se mueven a `.godconv/spill` (el handle
//! abierto los sigue) y las carpetas que quedan vacías se borran.

use std::fs;
use std::path::{Path, PathBuf};

pub const SPILL_DIR: &str = ".godconv";

pub struct LayoutFile<'a> {
    pub index: u32,
    pub name: &'a str,
    pub included: bool,
}

pub fn reconcile(output_dir: &Path, files: &[LayoutFile<'_>]) {
    if !output_dir.is_dir() {
        return;
    }
    let spill = output_dir.join(SPILL_DIR).join("spill");
    for file in files {
        let real = output_dir.join(normalize_rel(file.name));
        let hidden = spill.join(file.index.to_string());
        if file.included {
            restore_selected(&real, &hidden);
        } else {
            hide_unselected(output_dir, &real, &hidden);
        }
    }
    prune_empty_dirs(output_dir);
}

fn normalize_rel(name: &str) -> PathBuf {
    PathBuf::from(name.replace('/', std::path::MAIN_SEPARATOR_STR))
}

fn restore_selected(real: &Path, hidden: &Path) {
    if real.exists() || !hidden.is_file() {
        return;
    }
    if let Some(parent) = real.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::rename(hidden, real);
}

fn hide_unselected(root: &Path, real: &Path, hidden: &Path) {
    if !real.is_file() {
        return;
    }
    if let Some(parent) = hidden.parent() {
        let _ = fs::create_dir_all(parent);
        hide_dir(&root.join(SPILL_DIR));
    }
    if hidden.exists() {
        let _ = fs::remove_file(hidden);
    }
    if fs::rename(real, hidden).is_err() {
        let _ = fs::remove_file(real);
    }
    prune_parents(root, real);
}

fn hide_dir(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        extern "system" {
            fn SetFileAttributesW(name: *const u16, attrs: u32) -> i32;
        }
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            SetFileAttributesW(wide.as_ptr(), 0x2);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

fn prune_parents(root: &Path, file: &Path) {
    let Some(mut cursor) = file.parent() else {
        return;
    };
    while cursor.starts_with(root) && cursor != root {
        if !dir_is_empty(cursor) {
            break;
        }
        if fs::remove_dir(cursor).is_err() {
            break;
        }
        let Some(parent) = cursor.parent() else {
            break;
        };
        cursor = parent;
    }
}

fn prune_empty_dirs(root: &Path) {
    let mut dirs = Vec::new();
    collect_dirs(root, &mut dirs);
    dirs.sort_by_key(|path| std::cmp::Reverse(path.as_os_str().len()));
    for dir in dirs {
        if dir == root || dir.file_name().and_then(|n| n.to_str()) == Some(SPILL_DIR) {
            continue;
        }
        if dir_is_empty(&dir) {
            let _ = fs::remove_dir(&dir);
        }
    }
}

fn collect_dirs(path: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        let child = entry.path();
        if child.is_dir() {
            collect_dirs(&child, out);
            out.push(child);
        }
    }
}

fn dir_is_empty(path: &Path) -> bool {
    fs::read_dir(path)
        .map(|mut it| it.next().is_none())
        .unwrap_or(false)
}

#[cfg(test)]
fn open_like_engine(path: &Path) -> std::io::Result<std::fs::File> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
}

#[cfg(test)]
mod tests {
    use super::{open_like_engine, reconcile, LayoutFile};
    use std::fs;
    use std::io::{Read, Seek, SeekFrom, Write};

    #[test]
    fn hides_unselected_files_even_if_the_engine_has_them_open() {
        let root = std::env::temp_dir().join(format!("godconv-layout-{}", uuid::Uuid::new_v4()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Season 1")).unwrap();
        fs::create_dir_all(root.join("Season 2")).unwrap();
        let selected = root.join("Season 1/E01.mkv");
        let other = root.join("Season 1/E02.mkv");
        let season2 = root.join("Season 2/E01.mkv");
        fs::write(&selected, b"keep").unwrap();
        let mut held = open_like_engine(&other).unwrap();
        held.write_all(b"edge").unwrap();
        fs::write(&season2, b"nope").unwrap();

        reconcile(
            &root,
            &[
                LayoutFile {
                    index: 0,
                    name: "Season 1/E01.mkv",
                    included: true,
                },
                LayoutFile {
                    index: 1,
                    name: "Season 1/E02.mkv",
                    included: false,
                },
                LayoutFile {
                    index: 2,
                    name: "Season 2/E01.mkv",
                    included: false,
                },
            ],
        );

        assert!(selected.is_file());
        assert!(!other.exists());
        assert!(!root.join("Season 2").exists());
        assert!(root.join(".godconv/spill/1").is_file());
        held.seek(SeekFrom::Start(0)).unwrap();
        let mut buf = Vec::new();
        held.read_to_end(&mut buf).unwrap();
        assert_eq!(buf, b"edge");

        reconcile(
            &root,
            &[
                LayoutFile {
                    index: 0,
                    name: "Season 1/E01.mkv",
                    included: false,
                },
                LayoutFile {
                    index: 1,
                    name: "Season 1/E02.mkv",
                    included: true,
                },
                LayoutFile {
                    index: 2,
                    name: "Season 2/E01.mkv",
                    included: false,
                },
            ],
        );
        assert!(other.is_file() || root.join(".godconv/spill/1").is_file());
        let _ = fs::remove_dir_all(&root);
    }
}
