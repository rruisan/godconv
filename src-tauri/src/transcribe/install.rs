//! Instalación bajo demanda del motor (whisper.cpp), el modelo y el detector de voz, y aparte
//! del separador de hablantes (sherpa-onnx), que solo baja quien lo usa.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use tauri::AppHandle;

use super::download::download_file;
use super::layout::{
    diarizer_url, embedding_url, has_nvidia, release_url, segmentation_url, wanted_in_zip, Layout,
    CPU_ZIP, CUDA_ZIP, DIARIZER_FILES, DIARIZER_TAR, EMBEDDING, MODEL, MODEL_URL,
    SEGMENTATION_IN_TAR, SEGMENTATION_TAR, VAD, VAD_URL,
};

/// Evita que dos descargas instalen a la vez lo mismo.
static INSTALL_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Deja listo el motor. `on_progress(etapa, fracción 0..1)`. Sin nada que hacer, no hace nada.
pub async fn ensure_installed(
    app: &AppHandle,
    cancelled: &AtomicBool,
    mut on_progress: impl FnMut(&str, f32),
) -> Result<(), String> {
    let layout = Layout::of(app);
    if layout.is_installed() {
        return Ok(());
    }
    let _guard = INSTALL_LOCK.lock().await;
    if layout.is_installed() {
        return Ok(());
    }

    let (zip_name, zip_size) = if has_nvidia() { CUDA_ZIP } else { CPU_ZIP };
    let total = (zip_size + MODEL.1 + VAD.1) as f32;
    let mut finished = 0u64;

    if !layout.exe().is_file() {
        let zip = layout.root.join(zip_name);
        let base = finished;
        download_file(&release_url(zip_name), &zip, cancelled, |done, _| {
            on_progress(
                tr_str!("Descargando motor de voz", "Downloading the speech engine"),
                (base + done) as f32 / total,
            );
        })
        .await?;
        on_progress(
            tr_str!("Instalando motor de voz", "Installing the speech engine"),
            (base + zip_size) as f32 / total,
        );
        let (zip_for_task, dir) = (zip.clone(), layout.engine_dir());
        tokio::task::spawn_blocking(move || extract_engine(&zip_for_task, &dir))
            .await
            .map_err(|e| e.to_string())??;
        let _ = tokio::fs::remove_file(&zip).await;
    }
    finished += zip_size;

    if !layout.model().is_file() {
        let base = finished;
        download_file(MODEL_URL, &layout.model(), cancelled, |done, _| {
            on_progress(
                tr_str!("Descargando modelo de voz", "Downloading the speech model"),
                (base + done) as f32 / total,
            );
        })
        .await?;
    }
    finished += MODEL.1;

    if !layout.vad().is_file() {
        let base = finished;
        download_file(VAD_URL, &layout.vad(), cancelled, |done, _| {
            on_progress(
                tr_str!(
                    "Descargando detector de voz",
                    "Downloading the voice detector"
                ),
                (base + done) as f32 / total,
            );
        })
        .await?;
    }
    Ok(())
}

/// Deja listo el separador de hablantes. Mismo contrato que [`ensure_installed`].
pub async fn ensure_speakers_installed(
    app: &AppHandle,
    cancelled: &AtomicBool,
    mut on_progress: impl FnMut(&str, f32),
) -> Result<(), String> {
    let layout = Layout::of(app);
    if layout.has_diarizer() {
        return Ok(());
    }
    let _guard = INSTALL_LOCK.lock().await;
    if layout.has_diarizer() {
        return Ok(());
    }

    let missing_engine = !layout.diarizer_exe().is_file();
    let missing_segmentation = !layout.segmentation().is_file();
    let missing_embedding = !layout.embedding().is_file();
    let total = [
        (missing_engine, DIARIZER_TAR.1),
        (missing_segmentation, SEGMENTATION_TAR.1),
        (missing_embedding, EMBEDDING.1),
    ]
    .iter()
    .filter(|(missing, _)| *missing)
    .map(|(_, size)| size)
    .sum::<u64>()
    .max(1) as f32;
    let mut finished = 0u64;
    let stage = tr_str!(
        "Descargando separador de hablantes",
        "Downloading the speaker separator"
    );

    if missing_engine {
        let tar = layout.speakers_dir().join(DIARIZER_TAR.0);
        let base = finished;
        download_file(&diarizer_url(), &tar, cancelled, |done, _| {
            on_progress(stage, (base + done) as f32 / total);
        })
        .await?;
        on_progress(
            tr_str!(
                "Instalando separador de hablantes",
                "Installing the speaker separator"
            ),
            (base + DIARIZER_TAR.1) as f32 / total,
        );
        let dir = layout.diarizer_dir();
        let picks = DIARIZER_FILES
            .iter()
            .map(|name| (name.to_string(), dir.join(name)))
            .collect();
        unpack(tar, picks).await?;
        finished += DIARIZER_TAR.1;
    }

    if missing_segmentation {
        let tar = layout.speakers_dir().join(SEGMENTATION_TAR.0);
        let base = finished;
        download_file(&segmentation_url(), &tar, cancelled, |done, _| {
            on_progress(stage, (base + done) as f32 / total);
        })
        .await?;
        unpack(
            tar,
            vec![(SEGMENTATION_IN_TAR.into(), layout.segmentation())],
        )
        .await?;
        finished += SEGMENTATION_TAR.1;
    }

    if missing_embedding {
        let base = finished;
        download_file(
            &embedding_url(),
            &layout.embedding(),
            cancelled,
            |done, _| {
                on_progress(stage, (base + done) as f32 / total);
            },
        )
        .await?;
    }
    Ok(())
}

/// Saca `picks` del `.tar.bz2` y lo borra después.
async fn unpack(tar: PathBuf, picks: Vec<(String, PathBuf)>) -> Result<(), String> {
    let source = tar.clone();
    tokio::task::spawn_blocking(move || extract_from_tar_bz2(&source, &picks))
        .await
        .map_err(|e| e.to_string())??;
    let _ = tokio::fs::remove_file(&tar).await;
    Ok(())
}

/// `picks`: (nombre del archivo dentro del tar, sin carpeta; destino). Se escriben en el orden
/// de `picks` aunque en el tar vengan en otro, para que el último marque el final.
fn extract_from_tar_bz2(tar_path: &Path, picks: &[(String, PathBuf)]) -> Result<(), String> {
    let file = std::fs::File::open(tar_path).map_err(|e| e.to_string())?;
    let mut archive = tar::Archive::new(bzip2::read::BzDecoder::new(file));
    let mut found: Vec<Option<Vec<u8>>> = vec![None; picks.len()];
    let damaged = |e: std::io::Error| tr!("Paquete dañado: {e}", "Damaged package: {e}");
    let entries = archive.entries().map_err(damaged)?;
    for entry in entries {
        let mut entry = entry.map_err(damaged)?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let name = entry
            .path()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let Some(index) = picks
            .iter()
            .position(|(wanted, _)| wanted.eq_ignore_ascii_case(&name))
        else {
            continue;
        };
        let mut bytes = Vec::new();
        entry
            .read_to_end(&mut bytes)
            .map_err(|e| format!("{name}: {e}"))?;
        found[index] = Some(bytes);
    }
    for ((name, dest), bytes) in picks.iter().zip(found) {
        let bytes = bytes.ok_or_else(|| {
            tr!(
                "El paquete no contiene {name}.",
                "The package doesn't contain {name}."
            )
        })?;
        write_atomically(dest, &bytes).map_err(|e| format!("{name}: {e}"))?;
    }
    Ok(())
}

fn write_atomically(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut tmp_name = dest.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(".tmp");
    let tmp = dest.with_file_name(tmp_name);
    let mut out = std::fs::File::create(&tmp)?;
    out.write_all(bytes)?;
    out.flush()?;
    drop(out);
    std::fs::rename(&tmp, dest)
}

fn extract_engine(zip_path: &Path, dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| tr!("Zip dañado: {e}", "Damaged zip: {e}"))?;
    let mut exe_entry = None;
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(|e| e.to_string())?;
        if !entry.is_file() {
            continue;
        }
        let Some(name) = Path::new(entry.name())
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
        else {
            continue;
        };
        if !wanted_in_zip(&name) {
            continue;
        }
        if name.eq_ignore_ascii_case("whisper-cli.exe") {
            // Se extrae el último: su presencia es lo que marca el motor como instalado.
            exe_entry = Some(index);
            continue;
        }
        drop(entry);
        extract_entry(&mut archive, index, dir)?;
    }
    let index = exe_entry.ok_or(tr_str!(
        "El paquete del motor de voz no contiene whisper-cli.exe.",
        "The speech engine package doesn't contain whisper-cli.exe."
    ))?;
    extract_entry(&mut archive, index, dir)
}

fn extract_entry(
    archive: &mut zip::ZipArchive<std::fs::File>,
    index: usize,
    dir: &Path,
) -> Result<(), String> {
    let mut entry = archive.by_index(index).map_err(|e| e.to_string())?;
    let name = Path::new(entry.name())
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = dir.join(format!("{name}.tmp"));
    let mut out = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    std::io::copy(&mut entry, &mut out).map_err(|e| format!("{name}: {e}"))?;
    out.flush().map_err(|e| e.to_string())?;
    drop(out);
    std::fs::rename(&tmp, dir.join(&name)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    /// `GODCONV_WHISPER_ZIP=<zip> cargo test extracts_real_engine -- --ignored`
    #[test]
    #[ignore]
    fn extracts_real_engine() {
        let zip = std::env::var("GODCONV_WHISPER_ZIP").expect("GODCONV_WHISPER_ZIP");
        let dir = std::env::temp_dir().join(format!("godconv-engine-{}", uuid::Uuid::new_v4()));
        super::extract_engine(std::path::Path::new(&zip), &dir).unwrap();
        assert!(dir.join("whisper-cli.exe").is_file());
        assert!(dir.join("ggml-cuda.dll").is_file() || dir.join("ggml.dll").is_file());
        assert!(!dir.join("SDL2.dll").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Saca solo lo pedido, sin carpetas, y falla si falta algo.
    #[test]
    fn picks_files_out_of_tar_bz2() {
        use std::io::Write;

        let dir = std::env::temp_dir().join(format!("godconv-tar-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let tar_path = dir.join("pack.tar.bz2");
        {
            let file = std::fs::File::create(&tar_path).unwrap();
            let encoder = bzip2::write::BzEncoder::new(file, bzip2::Compression::fast());
            let mut builder = tar::Builder::new(encoder);
            for (name, body) in [
                ("pack/bin/tool.exe", b"exe".as_slice()),
                ("pack/bin/lib.dll", b"dll".as_slice()),
                ("pack/README.md", b"readme".as_slice()),
            ] {
                let mut header = tar::Header::new_gnu();
                header.set_size(body.len() as u64);
                header.set_mode(0o644);
                header.set_cksum();
                builder.append_data(&mut header, name, body).unwrap();
            }
            builder
                .into_inner()
                .unwrap()
                .finish()
                .unwrap()
                .flush()
                .unwrap();
        }

        let out = dir.join("out");
        let picks = vec![
            ("lib.dll".to_string(), out.join("lib.dll")),
            ("tool.exe".to_string(), out.join("tool.exe")),
        ];
        super::extract_from_tar_bz2(&tar_path, &picks).unwrap();
        assert_eq!(std::fs::read(out.join("tool.exe")).unwrap(), b"exe");
        assert_eq!(std::fs::read(out.join("lib.dll")).unwrap(), b"dll");
        assert!(!out.join("README.md").exists());

        let missing = vec![("nope.dll".to_string(), out.join("nope.dll"))];
        assert!(super::extract_from_tar_bz2(&tar_path, &missing).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `GODCONV_DIARIZER_TAR=<tar.bz2> cargo test extracts_real_diarizer -- --ignored`
    #[test]
    #[ignore]
    fn extracts_real_diarizer() {
        let tar = std::env::var("GODCONV_DIARIZER_TAR").expect("GODCONV_DIARIZER_TAR");
        let dir = std::env::temp_dir().join(format!("godconv-sherpa-{}", uuid::Uuid::new_v4()));
        let picks: Vec<_> = super::DIARIZER_FILES
            .iter()
            .map(|name| (name.to_string(), dir.join(name)))
            .collect();
        super::extract_from_tar_bz2(std::path::Path::new(&tar), &picks).unwrap();
        for name in super::DIARIZER_FILES {
            assert!(dir.join(name).is_file(), "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Descarga real del detector de voz (885 KB) y reanuda una descarga cortada.
    #[test]
    #[ignore]
    fn downloads_and_resumes() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let dir = std::env::temp_dir().join(format!("godconv-dl-{}", uuid::Uuid::new_v4()));
        let dest = dir.join("vad.bin");
        let cancelled = AtomicBool::new(false);
        let mut last = (0, 0);
        rt.block_on(super::download_file(
            super::VAD_URL,
            &dest,
            &cancelled,
            |d, t| last = (d, t),
        ))
        .unwrap();
        assert_eq!(std::fs::metadata(&dest).unwrap().len(), super::VAD.1);
        assert_eq!(last.0, super::VAD.1);

        // Simula un corte: parte del archivo como .part y reanuda.
        let full = std::fs::read(&dest).unwrap();
        std::fs::remove_file(&dest).unwrap();
        std::fs::write(dir.join("vad.bin.part"), &full[..300_000]).unwrap();
        rt.block_on(super::download_file(
            super::VAD_URL,
            &dest,
            &cancelled,
            |_, _| {},
        ))
        .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), full);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
