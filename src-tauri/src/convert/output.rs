use std::path::Path;

use crate::formats::{audio, subtitles};

pub fn output_path_for(
    input: &str,
    output_dir: &str,
    mode: &str,
    format: &str,
) -> Result<std::path::PathBuf, String> {
    let input_path = Path::new(input);
    let stem = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("salida");
    let ext = if mode == "audio" {
        audio::output_ext(format)?
    } else {
        subtitles::output_ext(format)?
    };
    Ok(unique_output(Path::new(output_dir), stem, ext, input_path))
}

pub fn unique_output(
    dir: &std::path::Path,
    stem: &str,
    ext: &str,
    input: &std::path::Path,
) -> std::path::PathBuf {
    let mut n = 0u32;
    loop {
        let name = if n == 0 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}-{n}.{ext}")
        };
        let candidate = dir.join(name);
        if !candidate.exists() && candidate != input {
            return candidate;
        }
        n += 1;
        if n > 10_000 {
            return dir.join(format!("{stem}-{}.{}", uuid::Uuid::new_v4(), ext));
        }
    }
}

pub(super) fn tmp_path(output: &Path) -> std::path::PathBuf {
    // FFmpeg elige el muxer por la extensión: `.wav.godtmp` falla con "Invalid argument".
    match output.extension().and_then(|e| e.to_str()) {
        Some(ext) => output.with_extension(format!("godtmp.{ext}")),
        None => {
            let mut tmp = output.as_os_str().to_os_string();
            tmp.push(".godtmp.bin");
            std::path::PathBuf::from(tmp)
        }
    }
}

pub(super) fn finalize(tmp: std::path::PathBuf, output: &Path) -> Result<(), String> {
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            tr!(
                "No se pudo crear la carpeta de salida: {e}",
                "Couldn't create the output folder: {e}"
            )
        })?;
    }
    if output.exists() {
        let _ = std::fs::remove_file(output);
    }
    std::fs::rename(&tmp, output).or_else(|_| {
        std::fs::copy(&tmp, output)
            .map(|_| {
                let _ = std::fs::remove_file(&tmp);
            })
            .map_err(|e| {
                tr!(
                    "No se pudo guardar el archivo de salida: {e}",
                    "Couldn't save the output file: {e}"
                )
            })
    })?;
    Ok(())
}
