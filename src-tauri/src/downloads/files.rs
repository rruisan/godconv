//! Clasificación de archivos descargados y utilidades de disco.

use std::path::{Path, PathBuf};

use crate::archives;

const VIDEO_EXTS: &[&str] = &[
    ".mkv", ".mp4", ".avi", ".m4v", ".mov", ".webm", ".ts", ".m2ts", ".wmv", ".flv",
];
const AUDIO_EXTS: &[&str] = &[
    ".mp3", ".flac", ".m4a", ".aac", ".ogg", ".opus", ".wav", ".wma",
];
const SUB_EXTS: &[&str] = &[
    ".srt", ".vtt", ".ass", ".ssa", ".sub", ".idx", ".sup", ".ttml", ".lrc", ".sbv",
];

pub(super) fn remove_empty_dir(path: &str) {
    let path = Path::new(path.trim());
    if path.as_os_str().is_empty() {
        return;
    }
    let Ok(mut entries) = std::fs::read_dir(path) else {
        return;
    };
    if entries.next().is_none() {
        let _ = std::fs::remove_dir(path);
    }
}

pub(super) fn paths_equal(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Borra las carpetas vacías de `dir` de abajo arriba, `dir` incluida si acaba vacía.
pub(super) fn prune_empty_dirs(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    let mut empty = true;
    for entry in entries.flatten() {
        let path = entry.path();
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if !(is_dir && prune_empty_dirs(&path)) {
            empty = false;
        }
    }
    empty && std::fs::remove_dir(dir).is_ok()
}

pub(super) fn collect_files(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    if depth > 8 || out.len() >= 50_000 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(t) if t.is_dir() => collect_files(&path, depth + 1, out),
            Ok(t) if t.is_file() => out.push(path),
            _ => {}
        }
    }
}

pub(super) fn scan_output_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    scan_output_files_inner(root, 0, &mut out);
    out
}

fn scan_output_files_inner(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    if depth > 6 || out.len() >= 400 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || name.starts_with(".godconv-") {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            if is_sample_file(&name) {
                continue;
            }
            scan_output_files_inner(&path, depth + 1, out);
        } else if meta.is_file() {
            out.push(path);
        }
    }
}

pub(super) fn matches_file_filter(name: &str, filter: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    match filter.to_ascii_lowercase().as_str() {
        "video" => {
            VIDEO_EXTS.iter().any(|ext| lower.ends_with(ext))
                || archives::is_archive_set_path(Path::new(&lower))
        }
        "audio" => AUDIO_EXTS.iter().any(|ext| lower.ends_with(ext)),
        _ => true,
    }
}

pub(super) fn is_subtitle_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SUB_EXTS.iter().any(|ext| lower.ends_with(ext))
}

pub(super) fn is_sample_file(name: &str) -> bool {
    let lower = name.replace('\\', "/").to_ascii_lowercase();
    if lower
        .split('/')
        .any(|part| part == "sample" || part == "samples" || part == "proof")
    {
        return true;
    }
    let file = lower.rsplit('/').next().unwrap_or(&lower);
    file.starts_with("sample.")
        || file.contains(".sample.")
        || file.contains("-sample.")
        || file.contains("_sample.")
        || file.contains(" sample.")
}

#[cfg(test)]
mod tests {
    use super::{is_sample_file, matches_file_filter};

    #[test]
    fn torrent_file_filter_skips_samples_and_keeps_video() {
        assert!(is_sample_file("Sample/clip.mkv"));
        assert!(is_sample_file("Movie-sample.mkv"));
        assert!(!is_sample_file("Interstellar.mkv"));
        assert!(matches_file_filter("film.mkv", "video"));
        assert!(matches_file_filter("pack.part1.rar", "video"));
        assert!(matches_file_filter("pack.part2.rar", "video"));
        assert!(matches_file_filter("pack.part1.rev", "video"));
        assert!(!matches_file_filter("ost.flac", "video"));
        assert!(matches_file_filter("ost.flac", "audio"));
    }
}
