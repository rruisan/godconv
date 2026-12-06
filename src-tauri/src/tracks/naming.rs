//! Nombres de archivo de las pistas extraídas (`Peli.spa.forced.srt`…).

use crate::probe::TrackInfo;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

fn title_adds_info(title: &str, language: Option<&str>) -> bool {
    let lower = title.to_ascii_lowercase();
    const KEEP: &[&str] = &[
        "forced",
        "sdh",
        "cc",
        "commentary",
        "comment",
        "director",
        "signs",
        "songs",
        "description",
        "hearing",
        "karaoke",
        "dub",
        "original",
        "fan",
    ];
    if KEEP.iter().any(|key| lower.contains(key)) {
        return true;
    }
    language.is_none()
}

/// `Peli.spa.forced`, `Peli.eng.sdh`, `Peli.eng.commentary`… sin extensión.
pub(super) fn track_basename(stem: &str, track: &TrackInfo) -> String {
    let mut parts = vec![stem.to_string()];
    let lang = track
        .language
        .as_deref()
        .map(slug)
        .filter(|s| !s.is_empty() && s != "und" && s != "unk");
    if let Some(lang) = &lang {
        parts.push(lang.clone());
    }
    if track.kind == "subtitle" && track.forced {
        parts.push("forced".into());
    }
    if track.kind == "subtitle" && track.hearing_impaired {
        parts.push("sdh".into());
    }
    if let Some(title) = track.title.as_deref().map(slug).filter(|s| !s.is_empty()) {
        if title_adds_info(&title, lang.as_deref()) && !parts[1..].contains(&title) {
            parts.push(title);
        }
    }
    if parts.len() == 1 {
        let prefix = if track.kind == "subtitle" { "s" } else { "a" };
        parts.push(format!("{prefix}{}", track.index));
    }
    parts.join(".")
}

/// Pistas repetidas (tres subtítulos `eng` sin título) → `.eng`, `.eng.2`, `.eng.3`.
#[cfg(test)]
pub(super) fn unique_track_path(
    video: &Path,
    track: &TrackInfo,
    ext: &str,
    used: &mut HashSet<String>,
) -> PathBuf {
    unique_track_path_in(video, false, track, ext, used)
}

/// Carpeta de pistas del vídeo: `<carpeta>/<nombre del vídeo>/` (o la actual si ya está dentro).
fn nested_dir(video: &Path) -> PathBuf {
    let parent = video.parent().unwrap_or(Path::new(""));
    let stem = video.file_stem().unwrap_or_default();
    if parent.file_name() == Some(stem) {
        parent.to_path_buf()
    } else {
        parent.join(stem)
    }
}

/// Con `nested`, las pistas van a `<carpeta del vídeo>/<nombre del vídeo>/`.
pub(super) fn unique_track_path_in(
    video: &Path,
    nested: bool,
    track: &TrackInfo,
    ext: &str,
    used: &mut HashSet<String>,
) -> PathBuf {
    let stem = video
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("pista");
    let base = track_basename(stem, track);
    let target_dir = if nested {
        nested_dir(video)
    } else {
        video.parent().unwrap_or(Path::new("")).to_path_buf()
    };
    for n in 1..10_000u32 {
        let name = if n == 1 {
            format!("{base}.{ext}")
        } else {
            format!("{base}.{n}.{ext}")
        };
        let candidate = target_dir.join(&name);
        if used.insert(candidate.to_string_lossy().to_lowercase()) {
            return candidate;
        }
    }
    target_dir.join(format!("{base}.{}.{ext}", uuid::Uuid::new_v4()))
}

pub(super) fn lang_label(track: &TrackInfo) -> String {
    track
        .language
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "und" && *s != "unk")
        .map(str::to_uppercase)
        .unwrap_or_else(|| tr!("sin idioma", "no language"))
}

pub(super) fn track_label(track: &TrackInfo) -> String {
    let kind = if track.kind == "subtitle" {
        tr_str!("subtítulo", "subtitle")
    } else {
        "audio"
    };
    match (
        track.language.as_deref().filter(|s| !s.is_empty()),
        track.title.as_deref().filter(|s| !s.is_empty()),
    ) {
        (Some(lang), Some(title)) => format!("{kind} {lang} ({title})"),
        (Some(lang), None) => format!("{kind} {lang}"),
        (None, Some(title)) => format!("{kind} {title}"),
        _ => format!("{kind} #{}", track.index),
    }
}

pub(super) fn slug(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        if ch.is_alphanumeric() {
            out.extend(ch.to_lowercase());
        } else if matches!(ch, ' ' | '-' | '_' | '.' | '+') {
            if !out.ends_with('-') {
                out.push('-');
            }
        }
    }
    out.trim_matches('-').chars().take(40).collect()
}
