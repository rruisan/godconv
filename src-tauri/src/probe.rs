use std::path::Path;

use serde_json::Value;
use tauri::AppHandle;

use crate::ffmpeg::run_capture;
use crate::types::ProbeResult;

const AUDIO_EXT: &[&str] = &[
    "mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "oga", "aiff", "aif", "wma", "ac3", "eac3",
    "dts", "amr", "ape", "wv", "caf", "mka", "mp2", "au", "m4b", "alac", "thd", "truehd",
];
const SUB_EXT: &[&str] = &["srt", "vtt", "ass", "ssa", "sub", "lrc", "sbv", "ttml", "dfxp", "xml", "txt", "smi", "idx", "sup"];
const VIDEO_EXT: &[&str] = &["mp4", "mkv", "webm", "avi", "mov", "m4v", "ts", "m2ts", "wmv", "flv", "mpeg", "mpg"];
const BITMAP_SUBS: &[&str] = &["hdmv_pgs_subtitle", "dvd_subtitle", "dvb_subtitle", "xsub", "pgssub"];

pub fn ext_of(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
}

pub async fn probe_path(app: &AppHandle, path: &str) -> ProbeResult {
    let p = Path::new(path);
    let name = p
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path)
        .to_string();
    let ext = ext_of(p);

    let fallback_kind = if SUB_EXT.contains(&ext.as_str()) {
        "subtitle"
    } else if AUDIO_EXT.contains(&ext.as_str()) {
        "audio"
    } else if VIDEO_EXT.contains(&ext.as_str()) {
        "video"
    } else {
        "unknown"
    };

    let args = vec![
        "-v".into(),
        "error".into(),
        "-print_format".into(),
        "json".into(),
        "-show_format".into(),
        "-show_streams".into(),
        path.to_string(),
    ];

    match run_capture(app, "ffprobe", args).await {
        Ok((stdout, stderr, code)) => {
            if code != 0 || stdout.is_empty() {
                let err = String::from_utf8_lossy(&stderr).trim().to_string();
                return ProbeResult {
                    path: path.to_string(),
                    name,
                    kind: fallback_kind.into(),
                    format_name: ext.clone(),
                    duration_ms: None,
                    warning: if err.is_empty() {
                        Some("No se pudo analizar el archivo. Se usará la extensión.".into())
                    } else {
                        Some(err)
                    },
                    has_audio: AUDIO_EXT.contains(&ext.as_str()) || VIDEO_EXT.contains(&ext.as_str()),
                    has_text_subs: SUB_EXT.contains(&ext.as_str()),
                    has_bitmap_subs: ext == "idx" || ext == "sup",
                };
            }
            parse_ffprobe(path, &name, &ext, fallback_kind, &stdout)
        }
        Err(err) => ProbeResult {
            path: path.to_string(),
            name,
            kind: fallback_kind.into(),
            format_name: ext.clone(),
            duration_ms: None,
            warning: Some(err),
            has_audio: AUDIO_EXT.contains(&ext.as_str()) || VIDEO_EXT.contains(&ext.as_str()),
            has_text_subs: SUB_EXT.contains(&ext.as_str()),
            has_bitmap_subs: ext == "idx" || ext == "sup",
        },
    }
}

fn parse_ffprobe(path: &str, name: &str, ext: &str, fallback_kind: &str, stdout: &[u8]) -> ProbeResult {
    let json: Value = serde_json::from_slice(stdout).unwrap_or(Value::Null);
    let format = json.get("format").cloned().unwrap_or(Value::Null);
    let format_name = format
        .get("format_name")
        .and_then(|v| v.as_str())
        .unwrap_or(ext)
        .to_string();
    let streams = json
        .get("streams")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let duration_ms = duration_from_probe(&format, &streams, path);

    let mut has_audio = false;
    let mut has_text_subs = false;
    let mut has_bitmap_subs = false;
    let mut has_video = false;

    for stream in &streams {
        let codec_type = stream.get("codec_type").and_then(|v| v.as_str()).unwrap_or("");
        let codec_name = stream.get("codec_name").and_then(|v| v.as_str()).unwrap_or("");
        match codec_type {
            "audio" => has_audio = true,
            "video" => has_video = true,
            "subtitle" => {
                if BITMAP_SUBS.contains(&codec_name) {
                    has_bitmap_subs = true;
                } else {
                    has_text_subs = true;
                }
            }
            _ => {}
        }
    }

    if SUB_EXT.contains(&ext) {
        has_text_subs = true;
        if ext == "idx" || ext == "sup" {
            has_bitmap_subs = true;
            has_text_subs = false;
        }
    }

    let kind = if fallback_kind == "subtitle" {
        "subtitle"
    } else if has_video {
        "video"
    } else if has_audio {
        "audio"
    } else if has_text_subs || has_bitmap_subs {
        "subtitle"
    } else {
        fallback_kind
    };

    let warning = if has_bitmap_subs && !has_text_subs {
        Some("Subtítulos de imagen (PGS). Se convertirán a texto con OCR de Windows; puede tardar.".into())
    } else {
        None
    };

    ProbeResult {
        path: path.to_string(),
        name: name.to_string(),
        kind: kind.into(),
        format_name,
        duration_ms,
        warning,
        has_audio,
        has_text_subs,
        has_bitmap_subs,
    }
}

fn json_number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_i64().map(|n| n as f64))
        .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
        .filter(|n| *n > 0.0)
}

fn duration_from_probe(format: &Value, streams: &[Value], path: &str) -> Option<i64> {
    if let Some(secs) = json_number(format.get("duration").unwrap_or(&Value::Null)) {
        return Some((secs * 1000.0).round() as i64);
    }
    for stream in streams {
        if let Some(secs) = json_number(stream.get("duration").unwrap_or(&Value::Null)) {
            return Some((secs * 1000.0).round() as i64);
        }
    }

    let size = json_number(format.get("size").unwrap_or(&Value::Null))
        .or_else(|| std::fs::metadata(path).ok().map(|m| m.len() as f64))?;
    let bit_rate = json_number(format.get("bit_rate").unwrap_or(&Value::Null)).or_else(|| {
        streams.iter().find_map(|stream| json_number(stream.get("bit_rate").unwrap_or(&Value::Null)))
    });
    let bit_rate = bit_rate.unwrap_or_else(|| {
        let ext = ext_of(Path::new(path));
        if ext == "thd" || ext == "truehd" {
            4_500_000.0
        } else {
            192_000.0
        }
    });
    let secs = (size * 8.0) / bit_rate;
    if secs.is_finite() && secs > 0.2 {
        Some((secs * 1000.0).round() as i64)
    } else {
        None
    }
}

