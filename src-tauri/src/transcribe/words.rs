//! Frases y palabras con tiempos a partir del JSON completo de whisper-cli (`-ojf`).
//!
//! Los tiempos de cada frase son fiables. Los de cada token no siempre: con `--vad`, whisper.cpp
//! (b5454) traduce al tiempo original los de las frases pero no los de sus tokens, que se quedan
//! en el tiempo del audio sin silencios. Por eso los tokens solo dan el reparto *dentro* de la
//! frase: se reescalan para que encajen entre su inicio y su fin.

use serde::Deserialize;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Word {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

#[derive(Debug, Clone)]
pub(super) struct Segment {
    pub start_ms: i64,
    pub end_ms: i64,
    pub words: Vec<Word>,
}

#[derive(Deserialize)]
struct Output {
    #[serde(default)]
    transcription: Vec<RawSegment>,
}

#[derive(Deserialize)]
struct RawSegment {
    offsets: Offsets,
    #[serde(default)]
    text: String,
    #[serde(default)]
    tokens: Vec<RawToken>,
}

#[derive(Deserialize, Clone, Copy)]
struct Offsets {
    from: i64,
    to: i64,
}

#[derive(Deserialize)]
struct RawToken {
    #[serde(default)]
    text: String,
    offsets: Option<Offsets>,
}

/// Texto de un archivo de whisper-cli. Whisper genera bytes, no caracteres: a veces corta una
/// letra de varios bytes (`¿`, `ñ`…) entre dos frases y deja UTF-8 inválido. Lo roto se quita;
/// el resto de la transcripción se conserva.
pub(super) fn whisper_text(raw: &[u8]) -> String {
    String::from_utf8_lossy(raw).replace(char::REPLACEMENT_CHARACTER, "")
}

/// Frases con voz, en orden. Las vacías se descartan.
pub(super) fn parse_segments(raw: &[u8]) -> Result<Vec<Segment>, String> {
    let output: Output = serde_json::from_str(&sanitize_json(raw)).map_err(|e| {
        tr!(
            "La transcripción detallada no se pudo leer: {e}",
            "Could not read the detailed transcription: {e}"
        )
    })?;
    let mut segments: Vec<Segment> = output
        .transcription
        .iter()
        .filter_map(segment_from_raw)
        .collect();
    segments.sort_by_key(|s| s.start_ms);
    Ok(segments)
}

fn segment_from_raw(raw: &RawSegment) -> Option<Segment> {
    let start_ms = raw.offsets.from.max(0);
    let end_ms = raw.offsets.to.max(start_ms);
    let words = words_from_tokens(&raw.tokens, start_ms, end_ms)
        .unwrap_or_else(|| spread_words(&raw.text, start_ms, end_ms));
    (!words.is_empty()).then_some(Segment {
        start_ms,
        end_ms,
        words,
    })
}

/// Agrupa los tokens en palabras (un token que empieza por espacio abre palabra nueva).
/// `None` si no hay tokens o sus tiempos no sirven.
fn words_from_tokens(tokens: &[RawToken], start_ms: i64, end_ms: i64) -> Option<Vec<Word>> {
    let mut pieces: Vec<(String, Offsets)> = Vec::new();
    for token in tokens.iter().filter(|t| !is_special(&t.text)) {
        if token.text.is_empty() {
            continue;
        }
        let offsets = token.offsets?;
        let opens_word = token.text.starts_with(char::is_whitespace);
        match pieces.last_mut() {
            Some((text, span)) if !opens_word => {
                text.push_str(&token.text);
                span.to = offsets.to;
            }
            _ => pieces.push((token.text.clone(), offsets)),
        }
    }
    pieces.retain(|(text, _)| !text.trim().is_empty());
    let first = pieces.first()?.1.from;
    let last = pieces.last()?.1.to;
    if last <= first {
        return None;
    }
    let span = (end_ms - start_ms) as f64;
    let scale = |t: i64| -> i64 {
        let ratio = ((t - first) as f64 / (last - first) as f64).clamp(0.0, 1.0);
        start_ms + (ratio * span).round() as i64
    };
    let mut words = Vec::with_capacity(pieces.len());
    let mut floor = start_ms;
    for (text, offsets) in pieces {
        let start = scale(offsets.from).max(floor);
        let end = scale(offsets.to).max(start);
        floor = start;
        words.push(Word {
            start_ms: start,
            end_ms: end,
            text: text.trim().to_string(),
        });
    }
    Some(words)
}

/// Sin tiempos por token: reparte la frase entre sus palabras según su longitud.
fn spread_words(text: &str, start_ms: i64, end_ms: i64) -> Vec<Word> {
    let parts: Vec<&str> = text.split_whitespace().collect();
    let weight = |w: &str| w.chars().count() as i64 + 1;
    let total: i64 = parts.iter().map(|w| weight(w)).sum();
    let span = end_ms - start_ms;
    let mut done = 0;
    parts
        .iter()
        .map(|part| {
            let start = start_ms + span * done / total.max(1);
            done += weight(part);
            Word {
                start_ms: start,
                end_ms: start_ms + span * done / total.max(1),
                text: part.to_string(),
            }
        })
        .collect()
}

/// `[_BEG_]`, `[_TT_150]`, `[_SOT_]`…: marcas internas de Whisper, no texto.
fn is_special(text: &str) -> bool {
    text.starts_with("[_") && text.ends_with(']')
}

/// Deja el JSON de whisper-cli en JSON válido. Solo escapa `"` y `\`, así que dentro del texto
/// puede haber caracteres de control, y los números con decimales pueden salir como `nan`,
/// `inf` o `-nan(ind)`. También aguanta UTF-8 roto.
fn sanitize_json(raw: &[u8]) -> String {
    let text = whisper_text(raw);
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;
    while let Some(c) = chars.next() {
        if in_string {
            if escaped {
                escaped = false;
                out.push(c);
            } else if c == '\\' {
                escaped = true;
                out.push(c);
            } else if c == '"' {
                in_string = false;
                out.push(c);
            } else if (c as u32) < 0x20 {
                out.push_str(&format!("\\u{:04x}", c as u32));
            } else {
                out.push(c);
            }
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
        } else if (c == 'e' || c == 'E') && out.ends_with(|p: char| p.is_ascii_digit()) {
            // Exponente de un número: `1.5e-05`.
            out.push(c);
        } else if c.is_ascii_alphabetic() {
            let mut word = String::from(c);
            while let Some(&next) = chars.peek() {
                if next.is_ascii_alphanumeric() || matches!(next, '(' | ')' | '_') {
                    word.push(next);
                    chars.next();
                } else {
                    break;
                }
            }
            match word.as_str() {
                "true" | "false" | "null" => out.push_str(&word),
                _ => out.push('0'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{parse_segments, sanitize_json, spread_words, whisper_text, Word};

    fn word(start_ms: i64, end_ms: i64, text: &str) -> Word {
        Word {
            start_ms,
            end_ms,
            text: text.into(),
        }
    }

    const SAMPLE: &str = r#"{
	"systeminfo": "AVX = 1 | CUDA = 1",
	"model": {"type": "large v3", "multilingual": true},
	"params": {"model": "C:\\Users\\usuario\\models\\ggml.bin", "language": "auto", "translate": false},
	"result": {"language": "es"},
	"transcription": [
		{
			"timestamps": {"from": "00:00:10,000", "to": "00:00:12,000"},
			"offsets": {"from": 10000, "to": 12000},
			"text": " Hola, ¿qué tal?",
			"tokens": [
				{"text": "[_BEG_]", "timestamps": {"from": "00:00:00,000", "to": "00:00:00,000"}, "offsets": {"from": 0, "to": 0}, "id": 50365, "p": 0.9, "t_dtw": -1},
				{"text": " Hola", "offsets": {"from": 0, "to": 500}, "id": 1, "p": 0.98, "t_dtw": -1},
				{"text": ",", "offsets": {"from": 500, "to": 600}, "id": 2, "p": nan, "t_dtw": -1},
				{"text": " ¿qué", "offsets": {"from": 1000, "to": 1400}, "id": 3, "p": 1.5e-05, "t_dtw": -1},
				{"text": " tal?", "offsets": {"from": 1400, "to": 2000}, "id": 4, "p": -nan(ind), "t_dtw": -1},
				{"text": "[_TT_100]", "offsets": {"from": 2000, "to": 2000}, "id": 50465, "p": 0.5, "t_dtw": -1}
			]
		},
		{
			"timestamps": {"from": "00:00:13,000", "to": "00:00:13,500"},
			"offsets": {"from": 13000, "to": 13500},
			"text": " ",
			"tokens": []
		}
	]
}"#;

    #[test]
    fn reads_words_rescaled_into_their_segment() {
        let segments = parse_segments(SAMPLE.as_bytes()).unwrap();
        assert_eq!(segments.len(), 1, "las frases vacías se descartan");
        let seg = &segments[0];
        assert_eq!((seg.start_ms, seg.end_ms), (10_000, 12_000));
        assert_eq!(
            seg.words,
            vec![
                word(10_000, 10_600, "Hola,"),
                word(11_000, 11_400, "¿qué"),
                word(11_400, 12_000, "tal?"),
            ]
        );
    }

    #[test]
    fn rescales_token_times_left_in_vad_time() {
        // Tokens a partir de 3 s (tiempo sin silencios), frase real a los 60 s.
        let json = r#"{"transcription": [{"offsets": {"from": 60000, "to": 64000}, "text": " a b",
            "tokens": [{"text": " a", "offsets": {"from": 3000, "to": 4000}},
                       {"text": " b", "offsets": {"from": 4000, "to": 5000}}]}]}"#;
        let seg = &parse_segments(json.as_bytes()).unwrap()[0];
        assert_eq!(
            seg.words,
            vec![word(60_000, 62_000, "a"), word(62_000, 64_000, "b")]
        );
    }

    #[test]
    fn falls_back_to_spreading_text_without_token_times() {
        let json = r#"{"transcription": [{"offsets": {"from": 0, "to": 1000}, "text": " uno dos",
            "tokens": [{"text": " uno"}, {"text": " dos"}]}]}"#;
        let seg = &parse_segments(json.as_bytes()).unwrap()[0];
        assert_eq!(seg.words, vec![word(0, 500, "uno"), word(500, 1000, "dos")]);
        assert_eq!(spread_words("", 0, 1000), vec![]);
    }

    #[test]
    fn survives_control_chars_and_broken_utf8() {
        let mut raw =
            br#"{"transcription": [{"offsets": {"from": 0, "to": 1000}, "text": " a"#.to_vec();
        raw.extend_from_slice(b"\n\t\xC3 b\"}]}");
        let seg = &parse_segments(&raw).unwrap()[0];
        let texts: Vec<&str> = seg.words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, ["a", "b"]);
    }

    #[test]
    fn drops_letters_whisper_cut_in_half() {
        // `¿` es C2 BF: Whisper dejó el primer byte al final de una frase y el segundo al
        // principio de la siguiente.
        assert_eq!(
            whisper_text(b"1\n00:00:01,000 --> 00:00:02,000\nmejorar \xC2\n\n2\n00:00:02,000 --> 00:00:03,000\n\xBFD\xC3\xB3nde?\n"),
            "1\n00:00:01,000 --> 00:00:02,000\nmejorar \n\n2\n00:00:02,000 --> 00:00:03,000\nDónde?\n"
        );
    }

    #[test]
    fn sanitizer_keeps_valid_json_intact() {
        let json = r#"{"a": [1, -2.5, 3e-05, 1E+2, true, false, null, "nan \"inf\" \\"]}"#;
        assert_eq!(sanitize_json(json.as_bytes()), json);
        assert_eq!(
            sanitize_json(br#"{"p": nan, "q": -inf, "r": -nan(ind)}"#),
            r#"{"p": 0, "q": -0, "r": -0}"#
        );
    }

    #[test]
    fn rejects_something_that_is_not_json() {
        assert!(parse_segments(b"whisper crashed").is_err());
    }
}
