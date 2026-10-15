use crate::types::Cue;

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
        other => return Err(format!("Formato de subtítulos no soportado: {other}")),
    })
}

pub fn parse_bytes(bytes: &[u8], ext: &str) -> Result<Vec<Cue>, String> {
    let text = decode_text(bytes);
    parse_text(&text, ext)
}

fn decode_text(bytes: &[u8]) -> String {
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
        other => return Err(format!("Formato de subtítulos no soportado: {other}")),
    };
    Ok(body.into_bytes())
}

fn parse_srt(text: &str) -> Vec<Cue> {
    let mut cues = Vec::new();
    let blocks = text.replace("\r\n", "\n").replace('\r', "\n");
    for block in blocks.split("\n\n") {
        let lines: Vec<&str> = block
            .lines()
            .map(str::trim_end)
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
        let mut idx = 0;
        if lines[0].chars().all(|c| c.is_ascii_digit()) {
            idx = 1;
        }
        if idx >= lines.len() {
            continue;
        }
        if let Some((start, end)) = parse_arrow_times(lines[idx]) {
            let text = lines[idx + 1..].join("\n");
            if !text.is_empty() {
                cues.push(Cue {
                    start_ms: start,
                    end_ms: end,
                    text,
                });
            }
        }
    }
    cues
}

fn parse_vtt(text: &str) -> Vec<Cue> {
    let cleaned = text
        .replace("\r\n", "\n")
        .lines()
        .filter(|l| {
            !l.starts_with("WEBVTT")
                && !l.starts_with("NOTE")
                && !l.starts_with("STYLE")
                && !l.starts_with("KIND")
        })
        .collect::<Vec<_>>()
        .join("\n");
    parse_srt(&cleaned)
}

fn parse_arrow_times(line: &str) -> Option<(i64, i64)> {
    let line = line.replace('.', ",");
    let mut parts = line.split("-->");
    let start = parse_timestamp(parts.next()?.trim())?;
    let end_raw = parts.next()?.trim();
    let end_token = end_raw.split_whitespace().next().unwrap_or(end_raw);
    let end = parse_timestamp(end_token)?;
    Some((start, end))
}

fn parse_timestamp(value: &str) -> Option<i64> {
    let value = value.trim().replace(',', ".");
    let (hms, frac) = value.split_once('.').unwrap_or((&value, "0"));
    let parts: Vec<&str> = hms.split(':').collect();
    let (h, m, s) = match parts.as_slice() {
        [m, s] => (0, m.parse::<i64>().ok()?, s.parse::<i64>().ok()?),
        [h, m, s] => (h.parse().ok()?, m.parse().ok()?, s.parse().ok()?),
        _ => return None,
    };
    let mut frac = frac.to_string();
    while frac.len() < 3 {
        frac.push('0');
    }
    let ms: i64 = frac.chars().take(3).collect::<String>().parse().ok()?;
    Some(((h * 3600 + m * 60 + s) * 1000) + ms)
}

fn parse_ass(text: &str) -> Vec<Cue> {
    let mut cues = Vec::new();
    for line in text.replace("\r\n", "\n").lines() {
        let lower = line.to_ascii_lowercase();
        if !lower.starts_with("dialogue:") {
            continue;
        }
        let payload = line.split_once(':').map(|(_, r)| r).unwrap_or("");
        let parts: Vec<&str> = payload.splitn(10, ',').collect();
        if parts.len() < 10 {
            continue;
        }
        let start = parse_ass_time(parts[1].trim());
        let end = parse_ass_time(parts[2].trim());
        if let (Some(start), Some(end)) = (start, end) {
            let text = strip_ass_tags(parts[9])
                .replace("\\N", "\n")
                .replace("\\n", "\n");
            cues.push(Cue {
                start_ms: start,
                end_ms: end,
                text,
            });
        }
    }
    cues
}

fn parse_ass_time(value: &str) -> Option<i64> {
    let (hms, frac) = value.split_once('.').unwrap_or((value, "0"));
    let parts: Vec<&str> = hms.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: i64 = parts[0].parse().ok()?;
    let m: i64 = parts[1].parse().ok()?;
    let s: i64 = parts[2].parse().ok()?;
    let mut frac = frac.to_string();
    if frac.len() == 2 {
        frac.push('0');
    }
    while frac.len() < 3 {
        frac.push('0');
    }
    let ms: i64 = frac.chars().take(3).collect::<String>().parse().ok()?;
    Some(((h * 3600 + m * 60 + s) * 1000) + ms)
}

fn strip_ass_tags(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '{' {
            while let Some(n) = chars.next() {
                if n == '}' {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out.trim().to_string()
}

fn parse_microdvd(text: &str) -> Vec<Cue> {
    const FPS: f64 = 23.976;
    let mut cues = Vec::new();
    for line in text.replace("\r\n", "\n").lines() {
        let line = line.trim();
        if !line.starts_with('{') {
            continue;
        }
        let rest = &line[1..];
        let Some((start_s, rest)) = rest.split_once('}') else {
            continue;
        };
        let rest = rest.strip_prefix('{').unwrap_or(rest);
        let Some((end_s, text)) = rest.split_once('}') else {
            continue;
        };
        let Ok(start_f) = start_s.parse::<f64>() else {
            continue;
        };
        let Ok(end_f) = end_s.parse::<f64>() else {
            continue;
        };
        cues.push(Cue {
            start_ms: ((start_f / FPS) * 1000.0).round() as i64,
            end_ms: ((end_f / FPS) * 1000.0).round() as i64,
            text: text.replace('|', "\n"),
        });
    }
    cues
}

fn parse_lrc(text: &str) -> Vec<Cue> {
    let mut raw: Vec<(i64, String)> = Vec::new();
    for line in text.replace("\r\n", "\n").lines() {
        let line = line.trim();
        if !line.starts_with('[') {
            continue;
        }
        let Some(end) = line.find(']') else { continue };
        let stamp = &line[1..end];
        if let Some(ms) = parse_lrc_time(stamp) {
            raw.push((ms, line[end + 1..].trim().to_string()));
        }
    }
    raw.sort_by_key(|(ms, _)| *ms);
    let mut cues = Vec::new();
    for i in 0..raw.len() {
        if raw[i].1.is_empty() {
            continue;
        }
        let end = raw.get(i + 1).map(|(t, _)| *t).unwrap_or(raw[i].0 + 3000);
        cues.push(Cue {
            start_ms: raw[i].0,
            end_ms: end.max(raw[i].0 + 200),
            text: raw[i].1.clone(),
        });
    }
    cues
}

fn parse_lrc_time(value: &str) -> Option<i64> {
    let (mm, rest) = value.split_once(':')?;
    let minutes: i64 = mm.parse().ok()?;
    let rest = rest.replace(',', ".");
    let seconds: f64 = rest.parse().ok()?;
    Some(minutes * 60_000 + (seconds * 1000.0).round() as i64)
}

fn parse_sbv(text: &str) -> Vec<Cue> {
    let mut cues = Vec::new();
    let blocks = text.replace("\r\n", "\n").replace('\r', "\n");
    for block in blocks.split("\n\n") {
        let mut lines = block.lines().filter(|l| !l.trim().is_empty());
        let Some(times) = lines.next() else { continue };
        let Some((start_s, end_s)) = times.split_once(',') else {
            continue;
        };
        if let (Some(start), Some(end)) = (parse_timestamp(start_s), parse_timestamp(end_s)) {
            let text = lines.collect::<Vec<_>>().join("\n");
            if !text.is_empty() {
                cues.push(Cue {
                    start_ms: start,
                    end_ms: end,
                    text,
                });
            }
        }
    }
    cues
}

fn parse_ttml(text: &str) -> Vec<Cue> {
    let mut cues = Vec::new();
    let lower = text.to_ascii_lowercase();
    let mut search = 0;
    while let Some(rel) = lower[search..].find("<p") {
        let start_tag = search + rel;
        let Some(tag_end_rel) = text[start_tag..].find('>') else {
            break;
        };
        let tag = &text[start_tag..start_tag + tag_end_rel];
        let begin = attr(tag, "begin").and_then(|v| parse_ttml_time(&v));
        let end = attr(tag, "end")
            .and_then(|v| parse_ttml_time(&v))
            .or_else(|| {
                begin.and_then(|b| {
                    attr(tag, "dur")
                        .and_then(|d| parse_ttml_time(&d))
                        .map(|d| b + d)
                })
            });
        let content_start = start_tag + tag_end_rel + 1;
        let close = text[content_start..]
            .to_ascii_lowercase()
            .find("</p>")
            .map(|i| content_start + i)
            .unwrap_or(text.len());
        let inner = strip_xml(&text[content_start..close]);
        if let (Some(start), Some(end)) = (begin, end) {
            if !inner.is_empty() {
                cues.push(Cue {
                    start_ms: start,
                    end_ms: end,
                    text: inner,
                });
            }
        }
        search = close + 4;
        if search >= text.len() {
            break;
        }
    }
    cues
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=");
    let lower = tag.to_ascii_lowercase();
    let idx = lower.find(&needle)?;
    let rest = &tag[idx + needle.len()..];
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let rest = &rest[1..];
    let end = rest.find(quote)?;
    Some(rest[..end].to_string())
}

fn parse_ttml_time(value: &str) -> Option<i64> {
    let value = value.trim();
    if let Some(clock) = value.strip_suffix('s') {
        if !clock.contains(':') {
            let secs: f64 = clock.parse().ok()?;
            return Some((secs * 1000.0).round() as i64);
        }
    }
    parse_timestamp(value).or_else(|| parse_ass_time(value))
}

fn strip_xml(text: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in text.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    html_unescape(&out)
        .replace("\n", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" br ", "\n")
}

fn html_unescape(text: &str) -> String {
    text.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<br>", "\n")
}

fn parse_txt(text: &str) -> Vec<Cue> {
    let srt = parse_srt(text);
    if !srt.is_empty() {
        return srt;
    }
    let mut cues = Vec::new();
    for (i, line) in text.replace("\r\n", "\n").lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let start = (i as i64) * 3000;
        cues.push(Cue {
            start_ms: start,
            end_ms: start + 3000,
            text: line.to_string(),
        });
    }
    cues
}

fn write_srt(cues: &[Cue]) -> String {
    let mut out = String::from("\u{feff}");
    for (i, cue) in cues.iter().enumerate() {
        out.push_str(&(i + 1).to_string());
        out.push('\n');
        out.push_str(&format_srt_time(cue.start_ms));
        out.push_str(" --> ");
        out.push_str(&format_srt_time(cue.end_ms));
        out.push('\n');
        out.push_str(cue.text.trim_end());
        out.push_str("\n\n");
    }
    out
}

fn write_vtt(cues: &[Cue]) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for cue in cues {
        out.push_str(&format_vtt_time(cue.start_ms));
        out.push_str(" --> ");
        out.push_str(&format_vtt_time(cue.end_ms));
        out.push('\n');
        out.push_str(cue.text.trim_end());
        out.push_str("\n\n");
    }
    out
}

fn write_ass(cues: &[Cue], ssa: bool) -> String {
    let mut out = String::from("[Script Info]\nScriptType: v4.00");
    if !ssa {
        out.push('+');
    }
    out.push_str("\nPlayResX: 1920\nPlayResY: 1080\nWrapStyle: 0\n\n[V4");
    if !ssa {
        out.push_str("+ ");
    } else {
        out.push(' ');
    }
    out.push_str("Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n");
    out.push_str("Style: Default,Arial,48,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,2,0,2,60,60,40,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n");
    for cue in cues {
        let text = cue.text.replace('\n', "\\N").replace(',', "，");
        out.push_str(&format!(
            "Dialogue: 0,{},{},Default,,0,0,0,,{}\n",
            format_ass_time(cue.start_ms),
            format_ass_time(cue.end_ms),
            text
        ));
    }
    out
}

fn write_microdvd(cues: &[Cue]) -> String {
    const FPS: f64 = 23.976;
    let mut out = String::new();
    for cue in cues {
        let start = ((cue.start_ms as f64 / 1000.0) * FPS).round() as i64;
        let end = ((cue.end_ms as f64 / 1000.0) * FPS).round() as i64;
        out.push_str(&format!(
            "{{{}}}{{{}}}{}\n",
            start,
            end,
            cue.text.replace('\n', "|")
        ));
    }
    out
}

fn write_lrc(cues: &[Cue]) -> String {
    let mut out = String::from("[ti:GodConv]\n\n");
    for cue in cues {
        out.push_str(&format_lrc_time(cue.start_ms));
        out.push_str(&cue.text.replace('\n', " "));
        out.push('\n');
    }
    out
}

fn write_sbv(cues: &[Cue]) -> String {
    let mut out = String::new();
    for cue in cues {
        out.push_str(&format_sbv_time(cue.start_ms));
        out.push(',');
        out.push_str(&format_sbv_time(cue.end_ms));
        out.push('\n');
        out.push_str(cue.text.trim_end());
        out.push_str("\n\n");
    }
    out
}

fn write_ttml(cues: &[Cue]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<tt xmlns=\"http://www.w3.org/ns/ttml\" xml:lang=\"es\">\n  <body>\n    <div>\n",
    );
    for cue in cues {
        let text = cue
            .text
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('\n', "<br/>");
        out.push_str(&format!(
            "      <p begin=\"{}\" end=\"{}\">{}</p>\n",
            format_ttml_time(cue.start_ms),
            format_ttml_time(cue.end_ms),
            text
        ));
    }
    out.push_str("    </div>\n  </body>\n</tt>\n");
    out
}

fn write_txt(cues: &[Cue]) -> String {
    let mut out = String::new();
    for cue in cues {
        out.push_str(&format_srt_time(cue.start_ms));
        out.push_str(" --> ");
        out.push_str(&format_srt_time(cue.end_ms));
        out.push('\n');
        out.push_str(cue.text.trim_end());
        out.push_str("\n\n");
    }
    out
}

fn hms_ms(ms: i64) -> (i64, i64, i64, i64) {
    let ms = ms.max(0);
    let h = ms / 3_600_000;
    let m = (ms % 3_600_000) / 60_000;
    let s = (ms % 60_000) / 1000;
    let milli = ms % 1000;
    (h, m, s, milli)
}

fn format_srt_time(ms: i64) -> String {
    let (h, m, s, milli) = hms_ms(ms);
    format!("{h:02}:{m:02}:{s:02},{milli:03}")
}

fn format_vtt_time(ms: i64) -> String {
    let (h, m, s, milli) = hms_ms(ms);
    format!("{h:02}:{m:02}:{s:02}.{milli:03}")
}

fn format_ass_time(ms: i64) -> String {
    let (h, m, s, milli) = hms_ms(ms);
    format!("{h}:{m:02}:{s:02}.{:02}", milli / 10)
}

fn format_lrc_time(ms: i64) -> String {
    let (h, m, s, milli) = hms_ms(ms);
    format!("[{:02}:{:02}.{:02}]", h * 60 + m, s, milli / 10)
}

fn format_sbv_time(ms: i64) -> String {
    let (h, m, s, milli) = hms_ms(ms);
    format!("{h}:{m:02}:{s:02}.{milli:03}")
}

fn format_ttml_time(ms: i64) -> String {
    format_vtt_time(ms)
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
