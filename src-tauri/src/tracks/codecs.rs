//! Argumentos de ffmpeg y extensiones según el códec de cada pista.

use crate::probe::TrackInfo;
use std::path::Path;

pub(super) fn input_args(video: &Path) -> Vec<String> {
    vec![
        "-y".into(),
        "-i".into(),
        video.to_string_lossy().into_owned(),
    ]
}

pub(super) fn copy_args(map: &str, kind: &str) -> Vec<String> {
    vec![
        "-map".into(),
        map.into(),
        "-map_metadata".into(),
        "-1".into(),
        "-map_chapters".into(),
        "-1".into(),
        format!("-c:{kind}"),
        "copy".into(),
    ]
}

pub(super) fn sub_args(map: &str, codec: &str) -> Vec<String> {
    vec![
        "-map".into(),
        map.into(),
        "-map_chapters".into(),
        "-1".into(),
        "-c:s".into(),
        codec.into(),
    ]
}

pub(super) fn muxer_args(ext: &str, tmp: &Path) -> Vec<String> {
    vec![
        "-f".into(),
        muxer_for_ext(ext).into(),
        tmp.to_string_lossy().into_owned(),
    ]
}

fn muxer_for_ext(ext: &str) -> &'static str {
    match ext {
        "ac3" => "ac3",
        "eac3" => "eac3",
        "thd" => "truehd",
        "dts" => "dts",
        "flac" => "flac",
        "mp3" => "mp3",
        "mp2" => "mp2",
        "m4a" => "ipod",
        "opus" => "opus",
        "ogg" => "ogg",
        "wma" => "asf",
        "wav" => "wav",
        "srt" => "srt",
        "vtt" => "webvtt",
        "ass" => "ass",
        "sup" => "sup",
        _ => "matroska",
    }
}

pub(super) fn ffmpeg_sub_codec(format: &str) -> Option<&'static str> {
    match format.trim().to_ascii_lowercase().as_str() {
        "srt" => Some("srt"),
        "vtt" | "webvtt" => Some("webvtt"),
        "ass" => Some("ass"),
        _ => None,
    }
}

pub(super) fn is_pgs(codec: &str) -> bool {
    matches!(codec, "hdmv_pgs_subtitle" | "pgssub")
}

/// Extensión con la que se guarda la pista copiada tal cual.
pub(super) fn output_ext(track: &TrackInfo) -> Option<&'static str> {
    if track.kind == "subtitle" {
        if track.is_bitmap {
            return Some(if is_pgs(&track.codec) { "sup" } else { "mks" });
        }
        return original_sub_ext(&track.codec).or(Some("srt"));
    }
    Some(match track.codec.as_str() {
        "ac3" => "ac3",
        "eac3" => "eac3",
        "truehd" | "mlp" => "thd",
        "dts" | "dca" => "dts",
        "flac" => "flac",
        "mp3" => "mp3",
        "mp2" => "mp2",
        "aac" | "mp4a" => "m4a",
        "opus" => "opus",
        "vorbis" => "ogg",
        "wmav1" | "wmav2" => "wma",
        "pcm_s16le" | "pcm_s24le" | "pcm_s32le" => "wav",
        "alac" => "m4a",
        _ => "mka",
    })
}

pub(super) fn original_sub_ext(codec: &str) -> Option<&'static str> {
    match codec {
        "ass" | "ssa" => Some("ass"),
        "webvtt" => Some("vtt"),
        "subrip" | "srt" => Some("srt"),
        _ => None,
    }
}

pub(super) fn needs_aac_bsf(codec: &str) -> bool {
    matches!(codec, "aac" | "mp4a")
}
