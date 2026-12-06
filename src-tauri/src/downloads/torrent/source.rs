//! Qué ha pegado el usuario (magnet, infohash, .torrent, URL) y qué título tiene.

use std::path::Path;

use librqbit::AddTorrent;

use crate::shared::paths;

pub(crate) fn looks_like_torrent_source(source: &str) -> bool {
    let s = source.trim();
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("magnet:") || looks_like_infohash(s) {
        return true;
    }
    if Path::new(s).is_file() {
        return true;
    }
    let no_query = lower.split(['?', '#']).next().unwrap_or(&lower);
    no_query.ends_with(".torrent")
}

pub(crate) fn looks_like_infohash(source: &str) -> bool {
    let s = source.trim();
    let hex = s.len() == 40 && s.chars().all(|c| c.is_ascii_hexdigit());
    let b32 = s.len() == 32
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() && !"01iloILO".contains(c));
    hex || b32
}

pub(super) fn is_strong_title(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty() && trimmed != "descarga" && !looks_like_infohash(trimmed)
}

pub(super) fn guess_torrent_title(source: &str) -> String {
    let s = source.trim();
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("magnet:") {
        if let Some(dn) = magnet_dn(s) {
            return dn;
        }
        if let Some(hash) = magnet_hash(s) {
            return hash;
        }
    }
    let path = Path::new(s);
    if path.is_file() {
        if let Ok(bytes) = std::fs::read(path) {
            if let Some(name) = torrent_info_name(&bytes) {
                return name;
            }
        }
        if let Some(stem) = path.file_stem().and_then(|n| n.to_str()) {
            if !stem.is_empty() {
                return stem.to_string();
            }
        }
    }
    if let Some(file) = url_basename(s) {
        let trimmed = file
            .trim_end_matches(".torrent")
            .trim_end_matches(".TORRENT");
        if !trimmed.is_empty() && trimmed != file {
            return paths::percent_decode(trimmed);
        }
    }
    "descarga".into()
}

fn magnet_dn(source: &str) -> Option<String> {
    let query = source.split_once('?')?.1;
    for part in query.split('&') {
        if let Some(value) = part.strip_prefix("dn=") {
            let decoded = paths::percent_decode(value);
            let decoded = decoded.trim();
            if !decoded.is_empty() {
                return Some(decoded.to_string());
            }
        }
    }
    None
}

fn magnet_hash(source: &str) -> Option<String> {
    let query = source.split_once('?').map(|(_, q)| q).unwrap_or(source);
    for part in query.split('&') {
        if let Some(value) = part.strip_prefix("xt=urn:btih:") {
            let hash = value.split('&').next().unwrap_or(value).trim();
            if !hash.is_empty() {
                return Some(hash.to_string());
            }
        }
    }
    None
}

fn url_basename(source: &str) -> Option<String> {
    let no_query = source.split(['?', '#']).next().unwrap_or(source);
    let name = no_query.rsplit(['/', '\\']).next().unwrap_or("");
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

fn torrent_info_name(bytes: &[u8]) -> Option<String> {
    let needle = b"4:name";
    let mut idx = 0usize;
    while idx + needle.len() < bytes.len() {
        if &bytes[idx..idx + needle.len()] != needle {
            idx += 1;
            continue;
        }
        let at = idx + needle.len();
        let rest = bytes.get(at..)?;
        let mut n = 0usize;
        let mut i = 0usize;
        while i < rest.len() && rest[i].is_ascii_digit() {
            n = n
                .saturating_mul(10)
                .saturating_add((rest[i] - b'0') as usize);
            i += 1;
            if n > 1024 {
                break;
            }
        }
        if i < rest.len() && rest[i] == b':' && n > 0 && n <= 512 {
            let start = at + i + 1;
            let end = start.checked_add(n)?;
            if let Ok(text) = std::str::from_utf8(bytes.get(start..end)?) {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
        idx = at;
    }
    None
}

pub(super) fn parse_add_source(source: &str) -> Result<AddTorrent<'static>, String> {
    let s = source.trim();
    if s.is_empty() {
        return Err(tr!(
            "Pega un magnet, un enlace .torrent o elige un archivo.",
            "Paste a magnet, a .torrent link or choose a file."
        ));
    }
    let path = Path::new(s);
    if path.is_file() {
        let bytes = std::fs::read(path).map_err(|e| {
            tr!(
                "No se pudo leer el .torrent: {e}",
                "Couldn't read the .torrent: {e}"
            )
        })?;
        if bytes.is_empty() {
            return Err(tr!(
                "El archivo .torrent está vacío.",
                "The .torrent file is empty."
            ));
        }
        return Ok(AddTorrent::TorrentFileBytes(bytes.into()));
    }

    let lower = s.to_ascii_lowercase();
    if lower.starts_with("magnet:") || lower.starts_with("http://") || lower.starts_with("https://")
    {
        return Ok(AddTorrent::from_url(s.to_string()));
    }
    if looks_like_infohash(s) {
        return Ok(AddTorrent::from_url(format!("magnet:?xt=urn:btih:{s}")));
    }
    Err(tr!(
        "No reconozco esa fuente. Usa un enlace de vídeo, magnet, infohash, .torrent o un HTTP al .torrent.",
        "Unrecognized source. Use a video link, magnet, infohash, .torrent or an HTTP link to the .torrent."
    ))
}

#[cfg(test)]
mod tests {
    use super::{looks_like_infohash, looks_like_torrent_source};

    #[test]
    fn infohash_detection() {
        assert!(looks_like_infohash(
            "cab507494d02ebb1178b38f2e9d7be299c86b862"
        ));
        assert!(!looks_like_infohash("not-a-hash"));
    }

    #[test]
    fn torrent_source_detection() {
        assert!(looks_like_torrent_source("magnet:?xt=urn:btih:abc"));
        assert!(looks_like_torrent_source(
            "https://example.com/file.torrent"
        ));
        assert!(!looks_like_torrent_source(
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        ));
    }

    #[test]
    fn torrent_title_from_magnet_and_bytes() {
        assert_eq!(
            super::guess_torrent_title("magnet:?xt=urn:btih:abc&dn=Mi%20Serie"),
            "Mi Serie"
        );
        let bytes = b"d4:infod4:name5:Helloee";
        assert_eq!(super::torrent_info_name(bytes).as_deref(), Some("Hello"));
    }
}
