//! Instalación bajo demanda del motor (whisper.cpp), el modelo y el detector de voz.

use std::io::Write;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use tauri::AppHandle;

use super::download::download_file;
use super::layout::{
    has_nvidia, release_url, wanted_in_zip, Layout, CPU_ZIP, CUDA_ZIP, MODEL, MODEL_URL, VAD,
    VAD_URL,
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
            on_progress("Descargando motor de voz", (base + done) as f32 / total);
        })
        .await?;
        on_progress("Instalando motor de voz", (base + zip_size) as f32 / total);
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
            on_progress("Descargando modelo de voz", (base + done) as f32 / total);
        })
        .await?;
    }
    finished += MODEL.1;

    if !layout.vad().is_file() {
        let base = finished;
        download_file(VAD_URL, &layout.vad(), cancelled, |done, _| {
            on_progress("Descargando detector de voz", (base + done) as f32 / total);
        })
        .await?;
    }
    Ok(())
}

fn extract_engine(zip_path: &Path, dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Zip dañado: {e}"))?;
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
    let index = exe_entry.ok_or("El paquete del motor de voz no contiene whisper-cli.exe.")?;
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
