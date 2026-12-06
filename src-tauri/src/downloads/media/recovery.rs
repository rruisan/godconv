//! Rescate de salidas que yt-dlp no pudo renombrar (antivirus, indexador…).

use crate::downloads::media::hub::{MediaHandle, MediaJobState};
use crate::downloads::media::ytdlp::runner::remember_file;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(super) fn looks_like_file_lock_error(stderr: &str) -> bool {
    stderr.lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        lower.contains("winerror 5")
            || lower.contains("winerror 32")
            || lower.contains("[errno 13]")
            || lower.contains("acceso denegado")
            || lower.contains("access is denied")
            || lower.contains("permission denied")
            || lower.contains("being used by another process")
            || lower.contains("utilizado por otro proceso")
            || lower.contains("el proceso no tiene acceso")
            || lower.contains("el proceso no puede obtener acceso")
    })
}

fn parse_rename_paths_from_stderr(stderr: &str) -> Option<(PathBuf, PathBuf)> {
    for line in stderr.lines().rev() {
        let Some(arrow) = line.find(" -> ") else {
            continue;
        };
        let dest_raw = strip_outer_quotes(line[arrow + 4..].trim());
        if dest_raw.is_empty() {
            continue;
        }
        let Some(src_raw) = extract_last_quoted(line[..arrow].trim()) else {
            continue;
        };
        if src_raw.is_empty() {
            continue;
        }
        return Some((
            unescape_python_path(&src_raw),
            unescape_python_path(&dest_raw),
        ));
    }
    None
}

fn strip_outer_quotes(s: &str) -> String {
    let s = s.trim();
    let bytes = s.as_bytes();
    if bytes.len() >= 2
        && (bytes[0] == b'\'' || bytes[0] == b'"')
        && bytes[0] == bytes[bytes.len() - 1]
    {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

fn extract_last_quoted(s: &str) -> Option<String> {
    let end = s.rfind(['\'', '"'])?;
    let quote = s[end..].chars().next()?;
    let start = s[..end].rfind(quote)?;
    Some(s[start + quote.len_utf8()..end].to_string())
}

fn unescape_python_path(raw: &str) -> PathBuf {
    if !raw.contains(r"\\") && !raw.contains(r"\'") && !raw.contains(r#"\""#) {
        return PathBuf::from(raw);
    }
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('\'') => out.push('\''),
                Some('"') => out.push('"'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    PathBuf::from(out)
}

fn strip_temp_component(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    let (stem, ext) = name.rsplit_once('.')?;
    let real_stem = stem.strip_suffix(".temp")?;
    if real_stem.is_empty() {
        return None;
    }
    Some(path.with_file_name(format!("{real_stem}.{ext}")))
}

pub(super) fn with_temp_component(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    let (stem, ext) = name.rsplit_once('.')?;
    if stem.ends_with(".temp") || stem.is_empty() || ext.is_empty() {
        return None;
    }
    Some(path.with_file_name(format!("{stem}.temp.{ext}")))
}

fn url_video_id(url: &str) -> Option<String> {
    let url = url.trim();
    if let Some(v) = url.split("v=").nth(1) {
        let id = v.split(['&', '#', '/']).next().unwrap_or("").trim();
        if !id.is_empty() {
            return Some(id.to_string());
        }
    }
    for marker in ["youtu.be/", "youtube.com/shorts/", "youtube.com/live/"] {
        if let Some(rest) = url.split(marker).nth(1) {
            let id = rest.split(['?', '&', '#', '/']).next().unwrap_or("").trim();
            if !id.is_empty() {
                return Some(id.to_string());
            }
        }
    }
    None
}

fn candidate_renames(snap: &MediaJobState, stderr: &str) -> Vec<(PathBuf, PathBuf)> {
    let mut out = Vec::new();
    let mut push = |src: PathBuf, dest: PathBuf| {
        if src != dest && !out.iter().any(|(s, d)| s == &src && d == &dest) {
            out.push((src, dest));
        }
    };

    if let Some((src, dest)) = parse_rename_paths_from_stderr(stderr) {
        push(src, dest);
    }

    let dir = PathBuf::from(&snap.output_dir);
    for file in &snap.files {
        let path = if Path::new(&file.name).is_absolute() {
            PathBuf::from(&file.name)
        } else {
            dir.join(&file.name)
        };
        if let Some(dest) = strip_temp_component(&path) {
            push(path.clone(), dest);
        }
        if let Some(temp) = with_temp_component(&path) {
            push(temp, path);
        }
    }

    if let Some(id) = url_video_id(&snap.url) {
        let needle = format!("[{id}]");
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if name.contains(&needle) {
                    if let Some(dest) = strip_temp_component(&path) {
                        push(path, dest);
                    }
                }
            }
        }
    }

    out
}

fn clear_readonly(path: &Path) {
    if let Ok(meta) = std::fs::metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            perms.set_readonly(false);
            let _ = std::fs::set_permissions(path, perms);
        }
    }
}

async fn robust_rename(src: &Path, dest: &Path) -> Result<(), String> {
    if src == dest {
        return Ok(());
    }
    if !src.exists() {
        if dest.is_file() {
            return Ok(());
        }
        return Err(tr!(
            "No está el fichero temporal",
            "The temporary file is missing"
        ));
    }

    const ATTEMPTS: u32 = 10;
    let mut last_err: Option<String> = None;

    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            let shift = attempt.min(4).saturating_sub(1);
            let ms = (200u64.saturating_mul(2u64.pow(shift))).min(2000);
            tokio::time::sleep(Duration::from_millis(ms)).await;
        }

        clear_readonly(src);
        if dest.exists() {
            clear_readonly(dest);
            let _ = std::fs::remove_file(dest);
        }

        match std::fs::rename(src, dest) {
            Ok(()) => return Ok(()),
            Err(e) => last_err = Some(e.to_string()),
        }

        match std::fs::copy(src, dest) {
            Ok(_) => {
                clear_readonly(src);
                let _ = std::fs::remove_file(src);
                if dest.is_file() {
                    return Ok(());
                }
            }
            Err(e) => last_err = Some(e.to_string()),
        }
    }

    Err(last_err.unwrap_or_else(|| {
        tr!(
            "No se pudo mover el archivo de salida",
            "Couldn't move the output file"
        )
    }))
}

pub(super) async fn recover_locked_output(handle: &MediaHandle, stderr: &str) -> bool {
    let pairs = {
        let snap = handle.state.lock().await;
        candidate_renames(&snap, stderr)
    };
    for (src, dest) in pairs {
        if robust_rename(&src, &dest).await.is_ok() {
            remember_file(handle, &dest.to_string_lossy()).await;
            return true;
        }
        if dest.is_file() && !src.exists() {
            if dest.metadata().map(|m| m.len() > 0).unwrap_or(false) {
                remember_file(handle, &dest.to_string_lossy()).await;
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{
        looks_like_file_lock_error, parse_rename_paths_from_stderr, strip_temp_component,
        unescape_python_path, url_video_id, with_temp_component,
    };
    use std::path::PathBuf;

    #[test]
    fn parses_windows_rename_error() {
        let err = r#"[WinError 5] Acceso denegado: 'C:\\Users\\usuario\\Downloads\\God Converter\\Canal Ejemplo - Lucía, sobre su viaje por la sierra： ＂No volvemos, ¿para qué？＂ [Qz8vN2kLp4T].temp.mp4' -> 'C:\\Users\\usuario\\Downloads\\God Converter\\Canal Ejemplo - Lucía, sobre su viaje por la sierra： ＂No volvemos, ¿para qué？＂ [Qz8vN2kLp4T].mp4'"#;
        let (src, dest) = parse_rename_paths_from_stderr(err).unwrap();
        assert!(src.ends_with("Canal Ejemplo - Lucía, sobre su viaje por la sierra： ＂No volvemos, ¿para qué？＂ [Qz8vN2kLp4T].temp.mp4"));
        assert!(dest.ends_with("Canal Ejemplo - Lucía, sobre su viaje por la sierra： ＂No volvemos, ¿para qué？＂ [Qz8vN2kLp4T].mp4"));
        assert!(!src.to_string_lossy().contains(r"\\"));
        assert!(looks_like_file_lock_error(err));
        assert!(!looks_like_file_lock_error("ERROR: Video unavailable"));
    }

    #[test]
    fn temp_component_roundtrip() {
        let path = PathBuf::from(r"C:\out\title [abc].temp.mp4");
        let dest = strip_temp_component(&path).unwrap();
        assert_eq!(dest.file_name().unwrap(), "title [abc].mp4");
        assert_eq!(with_temp_component(&dest).unwrap(), path);
        assert_eq!(
            url_video_id("https://www.youtube.com/watch?v=Qz8vN2kLp4T"),
            Some("Qz8vN2kLp4T".into())
        );
        let unescaped = unescape_python_path(r"C:\\Users\\usuario\\file.mp4");
        assert_eq!(unescaped, PathBuf::from(r"C:\Users\usuario\file.mp4"));
    }

    #[test]
    fn robust_rename_moves_temp_file() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = std::env::temp_dir().join(format!(
                "godconv-rename-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let src = dir.join("clip.temp.mp4");
            let dest = dir.join("clip.mp4");
            std::fs::write(&src, b"video").unwrap();
            super::robust_rename(&src, &dest).await.unwrap();
            assert_eq!(std::fs::read(&dest).unwrap(), b"video");
            assert!(!src.exists());
            let _ = std::fs::remove_dir_all(&dir);
        });
    }
}
