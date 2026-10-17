use crate::tracks::job::TrackJob;
use std::path::{Path, PathBuf};

pub(super) fn cleanup(jobs: &[TrackJob]) {
    for job in jobs {
        let _ = std::fs::remove_file(&job.tmp);
        if let Some((_, alt_tmp, _)) = &job.fallback {
            let _ = std::fs::remove_file(alt_tmp);
        }
    }
}

/// Restos de una extracción cortada (cierre de la app, corte de luz…).
pub(super) fn remove_stale_temps(video: &Path) {
    let (Some(dir), Some(stem)) = (video.parent(), video.file_stem().and_then(|s| s.to_str()))
    else {
        return;
    };
    for dir in [dir.to_path_buf(), dir.join(stem)] {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(stem) && name.contains(".godtmp.") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

pub(super) fn write_atomic(output: &Path, body: &[u8]) -> Result<(), String> {
    let tmp = tmp_beside(output);
    std::fs::write(&tmp, body).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("No se pudo escribir el subtítulo: {e}")
    })?;
    finalize(&tmp, output)
}

pub(super) fn finalize(tmp: &Path, output: &Path) -> Result<(), String> {
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("No se pudo crear la carpeta de salida: {e}"))?;
    }
    if output.exists() {
        let _ = std::fs::remove_file(output);
    }
    std::fs::rename(tmp, output).or_else(|_| {
        std::fs::copy(tmp, output)
            .map(|_| {
                let _ = std::fs::remove_file(tmp);
            })
            .map_err(|e| format!("No se pudo guardar el archivo extraído: {e}"))
    })
}

pub(super) fn tmp_beside(output: &Path) -> PathBuf {
    match output.extension().and_then(|e| e.to_str()) {
        Some(ext) => output.with_extension(format!("godtmp.{ext}")),
        None => output.with_extension("godtmp.bin"),
    }
}

pub fn torrent_file_path(output_dir: &str, name: &str) -> PathBuf {
    let mut path = PathBuf::from(output_dir);
    for segment in name.split(['/', '\\']) {
        let segment = segment.trim();
        if segment.is_empty() || segment == "." || segment == ".." {
            continue;
        }
        path.push(segment);
    }
    path
}
