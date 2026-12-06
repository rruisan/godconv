use std::path::Path;

use crate::probe::extensions::{ext_of, BITMAP_SUBS, SUB_EXT};
use crate::probe::model::{MediaStreamInfo, ProbeResult, TrackInfo};
use serde_json::Value;

pub fn streams_from_ffprobe(stdout: &[u8]) -> Vec<MediaStreamInfo> {
    let json: Value = serde_json::from_slice(stdout).unwrap_or(Value::Null);
    let streams = json
        .get("streams")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    streams.iter().filter_map(stream_info).collect()
}

fn stream_info(stream: &Value) -> Option<MediaStreamInfo> {
    let kind = match stream.get("codec_type").and_then(|v| v.as_str())? {
        "video" => "video",
        "audio" => "audio",
        "subtitle" => "subtitle",
        _ => return None,
    };
    let codec = stream
        .get("codec_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if codec.is_empty() {
        return None;
    }
    let tags = stream.get("tags").cloned().unwrap_or(Value::Null);
    let disposition = stream.get("disposition");
    Some(MediaStreamInfo {
        index: stream.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        kind: kind.into(),
        codec,
        profile: stream
            .get("profile")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "unknown")
            .map(ToOwned::to_owned),
        language: tag_value(&tags, "language").or_else(|| tag_value(&tags, "LANGUAGE")),
        title: tag_value(&tags, "title").or_else(|| tag_value(&tags, "TITLE")),
        channels: stream
            .get("channels")
            .and_then(|v| v.as_u64())
            .map(|n| n as u32),
        channel_layout: stream
            .get("channel_layout")
            .and_then(|v| v.as_str())
            .map(ToOwned::to_owned),
        sample_rate: stream
            .get("sample_rate")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse().ok()),
        width: stream
            .get("width")
            .and_then(|v| v.as_u64())
            .map(|n| n as u32),
        height: stream
            .get("height")
            .and_then(|v| v.as_u64())
            .map(|n| n as u32),
        bit_rate: stream
            .get("bit_rate")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse().ok())
            .or_else(|| stream.get("bit_rate").and_then(|v| v.as_u64())),
        frame_rate: stream
            .get("avg_frame_rate")
            .or_else(|| stream.get("r_frame_rate"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty() && *s != "0/0")
            .map(ToOwned::to_owned),
        attached_pic: disposition
            .and_then(|d| d.get("attached_pic"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            > 0,
    })
}

pub fn tracks_from_ffprobe(stdout: &[u8]) -> Vec<TrackInfo> {
    let json: Value = serde_json::from_slice(stdout).unwrap_or(Value::Null);
    let streams = json
        .get("streams")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    streams.iter().filter_map(track_from_stream).collect()
}

fn track_from_stream(stream: &Value) -> Option<TrackInfo> {
    let codec_type = stream
        .get("codec_type")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let kind = match codec_type {
        "audio" => "audio",
        "subtitle" => "subtitle",
        _ => return None,
    };
    let codec = stream
        .get("codec_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if codec.is_empty() {
        return None;
    }
    let tags = stream.get("tags").cloned().unwrap_or(Value::Null);
    let language = tag_value(&tags, "language").or_else(|| tag_value(&tags, "LANGUAGE"));
    let title = tag_value(&tags, "title").or_else(|| tag_value(&tags, "TITLE"));
    let channels = stream
        .get("channels")
        .and_then(|v| v.as_u64())
        .map(|n| n as u32);
    let index = stream.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    let flag = |key: &str| {
        stream
            .get("disposition")
            .and_then(|d| d.get(key))
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            > 0
    };
    Some(TrackInfo {
        index,
        kind: kind.into(),
        codec: codec.clone(),
        language,
        title,
        channels,
        is_bitmap: kind == "subtitle" && BITMAP_SUBS.contains(&codec.as_str()),
        forced: flag("forced"),
        hearing_impaired: flag("hearing_impaired"),
    })
}

fn tag_value(tags: &Value, key: &str) -> Option<String> {
    tags.get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

pub(super) fn parse_ffprobe(
    path: &str,
    name: &str,
    ext: &str,
    fallback_kind: &str,
    stdout: &[u8],
) -> ProbeResult {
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
        let codec_type = stream
            .get("codec_type")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let codec_name = stream
            .get("codec_name")
            .and_then(|v| v.as_str())
            .unwrap_or("");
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
        Some(tr!(
            "Subtítulos de imagen (PGS). Se convertirán a texto con OCR de Windows; puede tardar.",
            "Image subtitles (PGS). They'll be converted to text with Windows OCR; this may take a while."
        ))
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

pub(super) fn duration_from_probe(format: &Value, streams: &[Value], path: &str) -> Option<i64> {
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
        streams
            .iter()
            .find_map(|stream| json_number(stream.get("bit_rate").unwrap_or(&Value::Null)))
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

#[cfg(test)]
mod tests {
    use super::tracks_from_ffprobe;

    #[test]
    fn reads_audio_and_text_subs_and_skips_video() {
        let json = br#"{
            "streams": [
                {"index": 0, "codec_type": "video", "codec_name": "h264"},
                {"index": 1, "codec_type": "audio", "codec_name": "ac3", "channels": 6, "tags": {"language": "spa", "title": "Espanol"}},
                {"index": 2, "codec_type": "subtitle", "codec_name": "subrip", "tags": {"language": "eng"}},
                {"index": 3, "codec_type": "subtitle", "codec_name": "hdmv_pgs_subtitle", "tags": {"language": "spa"}}
            ]
        }"#;
        let tracks = tracks_from_ffprobe(json);
        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks[0].kind, "audio");
        assert_eq!(tracks[0].language.as_deref(), Some("spa"));
        assert_eq!(tracks[1].kind, "subtitle");
        assert!(!tracks[1].is_bitmap);
        assert!(tracks[2].is_bitmap);
    }

    #[test]
    fn reads_video_audio_and_subtitles() {
        let json = br#"{
            "streams": [
                {"index": 0, "codec_type": "video", "codec_name": "hevc", "profile": "Main 10", "width": 1920, "height": 1080, "avg_frame_rate": "24000/1001", "bit_rate": "4500000"},
                {"index": 1, "codec_type": "audio", "codec_name": "aac", "channels": 6, "channel_layout": "5.1", "sample_rate": "48000", "tags": {"language": "spa", "title": "Castellano"}},
                {"index": 2, "codec_type": "subtitle", "codec_name": "hdmv_pgs_subtitle", "tags": {"language": "eng"}},
                {"index": 3, "codec_type": "attachment", "codec_name": "ttf"}
            ]
        }"#;
        let streams = super::streams_from_ffprobe(json);
        assert_eq!(streams.len(), 3);
        assert_eq!(streams[0].kind, "video");
        assert_eq!(streams[0].codec, "hevc");
        assert_eq!(streams[0].height, Some(1080));
        assert_eq!(streams[0].bit_rate, Some(4_500_000));
        assert_eq!(streams[1].language.as_deref(), Some("spa"));
        assert_eq!(streams[1].channels, Some(6));
        assert_eq!(streams[2].codec, "hdmv_pgs_subtitle");
    }
}
