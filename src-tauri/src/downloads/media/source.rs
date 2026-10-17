use crate::downloads::torrent::source::looks_like_infohash;
use std::path::Path;

const MEDIA_HINTS: &[&str] = &[
    "youtube.com",
    "youtu.be",
    "youtube-nocookie.com",
    "music.youtube.com",
    "twitch.tv",
    "vimeo.com",
    "tiktok.com",
    "instagram.com",
    "facebook.com",
    "fb.watch",
    "x.com/",
    "twitter.com",
    "soundcloud.com",
    "dailymotion.com",
    "reddit.com",
    "bilibili.com",
    "rumble.com",
    "kick.com",
    "streamable.com",
    "bandcamp.com",
    "mixcloud.com",
];

pub fn is_media_url(source: &str) -> bool {
    let raw = source.trim();
    if raw.is_empty() {
        return false;
    }
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("magnet:") {
        return false;
    }
    if looks_like_infohash(raw) {
        return false;
    }
    if Path::new(raw).is_file() {
        return false;
    }

    let url_like =
        lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("www.");
    let known = MEDIA_HINTS.iter().any(|hint| lower.contains(hint));
    if !url_like && !known {
        return false;
    }

    let no_query = lower.split(['?', '#']).next().unwrap_or(&lower);
    if no_query.ends_with(".torrent") {
        return false;
    }
    true
}

pub fn normalize_media_url(source: &str) -> String {
    let s = source.trim();
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        s.to_string()
    } else {
        format!("https://{s}")
    }
}

pub(super) fn display_name_from_url(url: &str) -> String {
    url.split(['?', '#']).next().unwrap_or(url).to_string()
}

#[cfg(test)]
mod tests {
    use super::is_media_url;

    #[test]
    fn detects_typical_platforms() {
        assert!(is_media_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ"));
        assert!(is_media_url("https://youtu.be/xxxx"));
        assert!(is_media_url("youtu.be/xxxx"));
        assert!(is_media_url("https://www.tiktok.com/@user/video/123"));
        assert!(is_media_url("https://vimeo.com/123"));
        assert!(!is_media_url("magnet:?xt=urn:btih:abc"));
        assert!(!is_media_url("https://cdn.example.com/file.torrent"));
        assert!(!is_media_url("cab507494d02ebb1178b38f2e9d7be299c86b862"));
    }
}
