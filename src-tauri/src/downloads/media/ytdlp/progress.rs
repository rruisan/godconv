#[derive(Debug, Clone, Copy)]
pub(super) struct ProgressLine {
    pub(super) percent: f32,
    pub(super) total_bytes: Option<u64>,
    pub(super) speed: Option<u64>,
    pub(super) eta_secs: Option<u64>,
}

pub(super) fn parse_playlist_item(rest: &str) -> Option<(u32, u32)> {
    let rest = rest.strip_prefix("Downloading item ")?;
    let mut parts = rest.split(" of ");
    let index: u32 = parts.next()?.trim().parse().ok()?;
    let count: u32 = parts.next()?.trim().parse().ok()?;
    (index > 0 && count > 0).then_some((index, count))
}

pub(super) fn parse_download_progress(rest: &str) -> Option<ProgressLine> {
    let pct_idx = rest.find('%')?;
    let before = rest[..pct_idx].trim();
    let pct_str = before.rsplit(' ').next().unwrap_or(before);
    let percent: f32 = pct_str.parse().ok()?;
    if !percent.is_finite() {
        return None;
    }

    let after = rest[pct_idx + 1..].trim();
    let mut total_bytes = None;
    let mut speed = None;
    let mut eta_secs = None;

    if let Some(idx) = after.find("of ") {
        let size_part = after[idx + 3..].trim().trim_start_matches('~').trim();
        total_bytes = parse_leading_size(size_part);
    }
    if let Some(idx) = after.find("at ") {
        let speed_part = after[idx + 3..].trim();
        if !speed_part.to_ascii_lowercase().starts_with("unknown") {
            speed = parse_leading_size(speed_part);
        }
    }
    if let Some(eta_pos) = after.to_ascii_uppercase().find("ETA ") {
        let eta_part = after[eta_pos + 4..].trim();
        let token = eta_part.split_whitespace().next().unwrap_or("");
        eta_secs = parse_eta(token);
    }

    Some(ProgressLine {
        percent,
        total_bytes,
        speed,
        eta_secs,
    })
}

fn parse_leading_size(text: &str) -> Option<u64> {
    let text = text.trim();
    let mut num_end = 0;
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return None;
    }
    while num_end < chars.len() && (chars[num_end].is_ascii_digit() || chars[num_end] == '.') {
        num_end += 1;
    }
    if num_end == 0 {
        return None;
    }
    let value: f64 = chars[..num_end].iter().collect::<String>().parse().ok()?;
    let unit: String = chars[num_end..]
        .iter()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    if unit.is_empty() {
        return Some(value.round() as u64);
    }
    Some(iec_bytes(value, &unit))
}

fn iec_bytes(value: f64, unit: &str) -> u64 {
    let u = unit.trim().to_ascii_uppercase();
    let mul = if u.starts_with("KI") {
        1024.0
    } else if u.starts_with("MI") {
        1024.0 * 1024.0
    } else if u.starts_with("GI") {
        1024.0 * 1024.0 * 1024.0
    } else if u.starts_with("TI") {
        1024.0 * 1024.0 * 1024.0 * 1024.0
    } else if u.starts_with('K') {
        1000.0
    } else if u.starts_with('M') {
        1_000_000.0
    } else if u.starts_with('G') {
        1_000_000_000.0
    } else if u.starts_with('T') {
        1_000_000_000_000.0
    } else {
        1.0
    };
    (value * mul).max(0.0).round() as u64
}

fn parse_eta(token: &str) -> Option<u64> {
    if token.is_empty() || token.eq_ignore_ascii_case("unknown") || token == "-" {
        return None;
    }
    let parts: Vec<u64> = token.split(':').filter_map(|p| p.parse().ok()).collect();
    match parts.as_slice() {
        [s] => Some(*s),
        [m, s] => Some(m * 60 + s),
        [h, m, s] => Some(h * 3600 + m * 60 + s),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_download_progress, parse_eta, parse_leading_size, parse_playlist_item};

    #[test]
    fn progress_line() {
        let p = parse_download_progress("45.2% of  12.34MiB at  1.10MiB/s ETA 00:06").unwrap();
        assert!((p.percent - 45.2).abs() < 0.01);
        assert!(p.total_bytes.unwrap() > 12 * 1024 * 1024);
        assert!(p.speed.unwrap() > 1_000_000);
        assert_eq!(p.eta_secs, Some(6));
    }

    #[test]
    fn estimated_progress_line() {
        let p = parse_download_progress("12.3% of ~  50.00MiB at  500.00KiB/s ETA 01:02").unwrap();
        assert!((p.percent - 12.3).abs() < 0.01);
        assert_eq!(p.eta_secs, Some(62));
    }

    #[test]
    fn playlist_and_sizes() {
        assert_eq!(
            parse_playlist_item("Downloading item 3 of 12"),
            Some((3, 12))
        );
        assert_eq!(parse_eta("01:02:03"), Some(3723));
        assert!(parse_leading_size("2.50MiB at").unwrap() > 2 * 1024 * 1024);
    }
}
