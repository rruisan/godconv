use crate::formats::subtitles::Cue;

pub(super) fn parse_srt(text: &str) -> Vec<Cue> {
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

pub(super) fn parse_vtt(text: &str) -> Vec<Cue> {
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

pub(super) fn parse_ass(text: &str) -> Vec<Cue> {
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

pub(super) fn parse_microdvd(text: &str) -> Vec<Cue> {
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

pub(super) fn parse_lrc(text: &str) -> Vec<Cue> {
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

pub(super) fn parse_sbv(text: &str) -> Vec<Cue> {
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

pub(super) fn parse_ttml(text: &str) -> Vec<Cue> {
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

pub(super) fn parse_txt(text: &str) -> Vec<Cue> {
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
