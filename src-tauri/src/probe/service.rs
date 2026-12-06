use std::path::Path;

use crate::infra::sidecar::run_capture;
use crate::probe::extensions::{ext_of, AUDIO_EXT, SUB_EXT, VIDEO_EXT};
use crate::probe::model::{ProbeResult, ProbedTracks};
use crate::probe::parse::{duration_from_probe, parse_ffprobe, tracks_from_ffprobe};
use serde_json::Value;
use tauri::AppHandle;

pub async fn probe_tracks(app: &AppHandle, path: &str) -> Result<ProbedTracks, String> {
    let args = vec![
        "-v".into(),
        "error".into(),
        "-print_format".into(),
        "json".into(),
        "-show_format".into(),
        "-show_streams".into(),
        path.to_string(),
    ];
    let (stdout, stderr, code) = run_capture(app, "ffprobe", args).await?;
    if code != 0 || stdout.is_empty() {
        let err = String::from_utf8_lossy(&stderr).trim().to_string();
        return Err(if err.is_empty() {
            tr!(
                "No se pudieron leer las pistas del vídeo.",
                "Couldn't read the video's tracks."
            )
        } else {
            err
        });
    }
    let json: Value = serde_json::from_slice(&stdout).unwrap_or(Value::Null);
    let format = json.get("format").cloned().unwrap_or(Value::Null);
    let streams = json
        .get("streams")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    Ok(ProbedTracks {
        tracks: tracks_from_ffprobe(&stdout),
        duration_ms: duration_from_probe(&format, &streams, path),
    })
}

pub(crate) fn container_header_ready(path: &str) -> bool {
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(_) => return false,
    };
    let mut buf = [0u8; 16];
    let n = std::io::Read::read(&mut file, &mut buf).unwrap_or(0);
    if n < 4 || buf[..n].iter().all(|byte| *byte == 0) {
        return false;
    }
    buf.starts_with(&[0x1A, 0x45, 0xDF, 0xA3])
        || (n >= 8 && &buf[4..8] == b"ftyp")
        || buf.starts_with(b"RIFF")
        || buf.starts_with(b"OggS")
        || buf.starts_with(b"fLaC")
        || buf.starts_with(b"ID3")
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
                        Some(tr!(
                            "No se pudo analizar el archivo. Se usará la extensión.",
                            "Couldn't analyze the file. Its extension will be used."
                        ))
                    } else {
                        Some(err)
                    },
                    has_audio: AUDIO_EXT.contains(&ext.as_str())
                        || VIDEO_EXT.contains(&ext.as_str()),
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
