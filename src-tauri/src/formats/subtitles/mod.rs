//! Subtítulos de texto: detección de codificación, lectura de cualquier formato a
//! `Cue` y escritura al formato pedido.

mod parse;
mod write;

use crate::formats::subtitles::parse::{
    parse_ass, parse_lrc, parse_microdvd, parse_sbv, parse_srt, parse_ttml, parse_txt, parse_vtt,
};
use crate::formats::subtitles::write::{
    write_ass, write_lrc, write_microdvd, write_sbv, write_srt, write_ttml, write_txt, write_vtt,
};

#[derive(Debug, Clone)]
pub struct Cue {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

pub fn output_ext(format: &str) -> Result<&'static str, String> {
    Ok(match format.to_lowercase().as_str() {
        "srt" => "srt",
        "vtt" | "webvtt" => "vtt",
        "ass" => "ass",
        "ssa" => "ssa",
        "sub" | "microdvd" => "sub",
        "lrc" => "lrc",
        "sbv" => "sbv",
        "ttml" | "dfxp" => "ttml",
        "txt" => "txt",
        other => return Err(unsupported(other)),
    })
}

pub fn parse_bytes(bytes: &[u8], ext: &str) -> Result<Vec<Cue>, String> {
    let text = decode_text(bytes);
    parse_text(&text, ext)
}

pub fn decode_text(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        let u16s: Vec<u16> = bytes[2..]
            .chunks(2)
            .map(|c| u16::from_le_bytes([c[0], c.get(1).copied().unwrap_or(0)]))
            .collect();
        return String::from_utf16_lossy(&u16s);
    }
    let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
    detector.feed(bytes, true);
    let encoding = detector.guess(None, chardetng::Utf8Detection::Allow);
    encoding.decode(bytes).0.into_owned()
}

pub fn parse_text(text: &str, ext: &str) -> Result<Vec<Cue>, String> {
    let trimmed = text.trim_start_matches('\u{feff}');
    let ext = ext.to_lowercase();
    let mut cues = match ext.as_str() {
        "srt" => parse_srt(trimmed),
        "vtt" | "webvtt" => parse_vtt(trimmed),
        "ass" | "ssa" => parse_ass(trimmed),
        "sub" => parse_microdvd(trimmed),
        "lrc" => parse_lrc(trimmed),
        "sbv" => parse_sbv(trimmed),
        "ttml" | "dfxp" | "xml" => parse_ttml(trimmed),
        "txt" => parse_txt(trimmed),
        _ => Vec::new(),
    };
    if cues.is_empty() {
        cues = parse_srt(trimmed);
    }
    if cues.is_empty() {
        cues = parse_vtt(trimmed);
    }
    if cues.is_empty() {
        cues = parse_ass(trimmed);
    }
    if cues.is_empty() {
        cues = parse_sbv(trimmed);
    }
    if cues.is_empty() {
        cues = parse_lrc(trimmed);
    }
    if cues.is_empty() {
        cues = parse_microdvd(trimmed);
    }
    if cues.is_empty() {
        cues = parse_ttml(trimmed);
    }
    Ok(cues)
}

pub fn write_format(cues: &[Cue], format: &str) -> Result<Vec<u8>, String> {
    let body = match format.to_lowercase().as_str() {
        "srt" => write_srt(cues),
        "vtt" | "webvtt" => write_vtt(cues),
        "ass" => write_ass(cues, false),
        "ssa" => write_ass(cues, true),
        "sub" | "microdvd" => write_microdvd(cues),
        "lrc" => write_lrc(cues),
        "sbv" => write_sbv(cues),
        "ttml" | "dfxp" => write_ttml(cues),
        "txt" => write_txt(cues),
        other => return Err(unsupported(other)),
    };
    Ok(body.into_bytes())
}

fn unsupported(other: &str) -> String {
    tr!(
        "Formato de subtítulos no soportado: {other}",
        "Unsupported subtitle format: {other}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srt_to_vtt() {
        let src = "1\n00:00:01,000 --> 00:00:02,500\nHola mundo\n\n";
        let cues = parse_text(src, "srt").unwrap();
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].text, "Hola mundo");
        let vtt = String::from_utf8(write_format(&cues, "vtt").unwrap()).unwrap();
        assert!(vtt.contains("WEBVTT"));
        assert!(vtt.contains("00:00:01.000 --> 00:00:02.500"));
    }
}
