use std::path::Path;

pub(super) const AUDIO_EXT: &[&str] = &[
    "mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "oga", "aiff", "aif", "wma", "ac3", "eac3",
    "dts", "amr", "ape", "wv", "caf", "mka", "mp2", "au", "m4b", "alac", "thd", "truehd",
];
pub(super) const SUB_EXT: &[&str] = &[
    "srt", "vtt", "ass", "ssa", "sub", "lrc", "sbv", "ttml", "dfxp", "xml", "txt", "smi", "idx",
    "sup",
];
pub(super) const VIDEO_EXT: &[&str] = &[
    "mp4", "mkv", "webm", "avi", "mov", "m4v", "ts", "m2ts", "wmv", "flv", "mpeg", "mpg",
];
pub(crate) const BITMAP_SUBS: &[&str] = &[
    "hdmv_pgs_subtitle",
    "dvd_subtitle",
    "dvb_subtitle",
    "xsub",
    "pgssub",
];

pub fn ext_of(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
}

pub fn is_video_path(path: &Path) -> bool {
    VIDEO_EXT.contains(&ext_of(path).as_str())
}

pub fn is_audio_path(path: &Path) -> bool {
    AUDIO_EXT.contains(&ext_of(path).as_str())
}
