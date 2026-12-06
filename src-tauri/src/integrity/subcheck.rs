//! Comprobación de subtítulos: los de texto se leen y se revisan sus tiempos y su
//! codificación; los PGS (`.sup`, imagen de Blu-ray) se recorren segmento a segmento.

use crate::formats::subtitles::{self, Cue};
use crate::integrity::model::{Issue, IssueKind, Verdict};

/// Extensiones de subtítulo que se comprueban (no `.txt` ni `.xml`: suelen ser otra cosa).
pub(crate) const CHECKED_SUB_EXT: &[&str] = &[
    "srt", "vtt", "ass", "ssa", "sub", "sbv", "ttml", "dfxp", "lrc", "sup",
];

/// `.sub` puede ser texto (MicroDVD) o imagen de DVD (VobSub, con su `.idx`).
pub(crate) fn is_vobsub(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x00, 0x00, 0x01, 0xBA])
}

pub(crate) fn check_text(bytes: &[u8], ext: &str, media_duration: Option<f64>) -> Vec<Issue> {
    let mut issues = Vec::new();
    if bytes.iter().all(|b| b.is_ascii_whitespace()) {
        issues.push(Issue::new(
            IssueKind::SubtitleEmpty,
            Verdict::Damaged,
            tr_str!("El subtítulo está vacío", "The subtitle is empty"),
        ));
        return issues;
    }
    let text = subtitles::decode_text(bytes);
    let chars = text.chars().count().max(1);
    let broken = text.chars().filter(|c| *c == '\u{FFFD}').count();
    if broken * 200 > chars {
        issues.push(
            Issue::new(
                IssueKind::SubtitleEncoding,
                Verdict::Warning,
                tr_str!(
                    "Texto con caracteres irreconocibles (codificación equivocada o archivo dañado)",
                    "Text with unrecognizable characters (wrong encoding or damaged file)"
                ),
            )
            .times(broken as u32),
        );
    }
    let cues = match subtitles::parse_text(&text, ext) {
        Ok(cues) => cues,
        Err(err) => {
            issues.push(Issue::new(
                IssueKind::Unreadable,
                Verdict::Unreadable,
                tr!(
                    "No se puede leer el subtítulo: {err}",
                    "Can't read the subtitle: {err}"
                ),
            ));
            return issues;
        }
    };
    issues.extend(check_cues(&cues, ext, media_duration));
    issues
}

pub(crate) fn check_cues(cues: &[Cue], ext: &str, media_duration: Option<f64>) -> Vec<Issue> {
    let mut issues = Vec::new();
    let with_text: Vec<&Cue> = cues.iter().filter(|c| !c.text.trim().is_empty()).collect();
    if with_text.is_empty() {
        issues.push(Issue::new(
            IssueKind::SubtitleEmpty,
            Verdict::Damaged,
            tr_str!(
                "El subtítulo no tiene ninguna frase legible",
                "The subtitle has no readable lines"
            ),
        ));
        return issues;
    }
    let total = with_text.len();
    let inverted = with_text.iter().filter(|c| c.end_ms < c.start_ms).count();
    let negative = with_text.iter().filter(|c| c.start_ms < 0).count();
    let endless = with_text
        .iter()
        .filter(|c| c.end_ms - c.start_ms > 60_000)
        .count();
    // En ASS las líneas pueden ir por capas, no por tiempo: el orden no dice nada.
    let unordered = if matches!(ext, "ass" | "ssa") {
        0
    } else {
        with_text
            .windows(2)
            .filter(|w| w[1].start_ms + 1000 < w[0].start_ms)
            .count()
    };
    if inverted + negative > 0 {
        issues.push(
            Issue::new(
                IssueKind::SubtitleTiming,
                Verdict::Warning,
                tr!(
                    "{} frases con tiempos imposibles",
                    "{} lines with impossible timings",
                    inverted + negative
                ),
            )
            .times((inverted + negative) as u32),
        );
    }
    if unordered * 20 > total {
        issues.push(
            Issue::new(
                IssueKind::SubtitleTiming,
                Verdict::Warning,
                tr!(
                    "{unordered} frases fuera de orden",
                    "{unordered} lines out of order"
                ),
            )
            .times(unordered as u32),
        );
    }
    if endless > 3 {
        issues.push(
            Issue::new(
                IssueKind::SubtitleTiming,
                Verdict::Warning,
                tr!(
                    "{endless} frases duran más de un minuto en pantalla",
                    "{endless} lines stay on screen for over a minute"
                ),
            )
            .times(endless as u32),
        );
    }
    if let Some(duration) = media_duration.filter(|d| *d > 60.0) {
        let limit_ms = ((duration + 5.0) * 1000.0) as i64;
        let beyond: Vec<&&Cue> = with_text.iter().filter(|c| c.start_ms > limit_ms).collect();
        if !beyond.is_empty() {
            let severity = if beyond.len() * 5 > total {
                Verdict::Damaged
            } else {
                Verdict::Warning
            };
            issues.push(
                Issue::new(
                    IssueKind::SubtitleOutOfRange,
                    severity,
                    tr!(
                        "{} frases después del final del vídeo (otro montaje o FPS distintos)",
                        "{} lines after the end of the video (different cut or frame rate)",
                        beyond.len()
                    ),
                )
                .at(beyond[0].start_ms as f64 / 1000.0, None)
                .times(beyond.len() as u32),
            );
        }
    }
    issues
}

/// Recorre un `.sup` de PGS: cada segmento es `PG` + PTS + DTS + tipo + tamaño + datos.
pub(crate) fn check_pgs(bytes: &[u8], media_duration: Option<f64>) -> Vec<Issue> {
    let mut issues = Vec::new();
    let mut pos = 0usize;
    let mut display_sets = 0u32;
    let mut last_pts: Option<u64> = None;
    let mut regressions = 0u32;
    let mut last_time = 0.0f64;
    while pos < bytes.len() {
        if bytes.len() - pos < 13 {
            issues.push(
                Issue::new(
                    IssueKind::Truncated,
                    Verdict::Warning,
                    tr_str!(
                        "El subtítulo de imagen acaba a medio segmento",
                        "The image subtitle ends mid-segment"
                    ),
                )
                .at(last_time, None),
            );
            break;
        }
        if &bytes[pos..pos + 2] != b"PG" {
            issues.push(
                Issue::new(
                    IssueKind::SubtitleStructure,
                    Verdict::Damaged,
                    tr!(
                        "Estructura PGS rota en el byte {pos}",
                        "Broken PGS structure at byte {pos}"
                    ),
                )
                .at(last_time, None),
            );
            break;
        }
        let pts = u32::from_be_bytes([
            bytes[pos + 2],
            bytes[pos + 3],
            bytes[pos + 4],
            bytes[pos + 5],
        ]) as u64;
        let kind = bytes[pos + 10];
        let size = u16::from_be_bytes([bytes[pos + 11], bytes[pos + 12]]) as usize;
        if let Some(prev) = last_pts {
            if pts + 90_000 < prev {
                regressions += 1;
            }
        }
        last_pts = Some(pts);
        last_time = pts as f64 / 90_000.0;
        if kind == 0x80 {
            display_sets += 1;
        }
        pos += 13 + size;
    }
    if pos > bytes.len() {
        issues.push(
            Issue::new(
                IssueKind::Truncated,
                Verdict::Warning,
                tr_str!(
                    "El último segmento del subtítulo de imagen está cortado",
                    "The last segment of the image subtitle is cut off"
                ),
            )
            .at(last_time, None),
        );
    }
    if display_sets == 0 {
        issues.push(Issue::new(
            IssueKind::SubtitleEmpty,
            Verdict::Damaged,
            tr_str!(
                "El subtítulo de imagen no tiene ninguna pantalla",
                "The image subtitle has no screens"
            ),
        ));
    }
    if regressions > 0 {
        issues.push(
            Issue::new(
                IssueKind::SubtitleTiming,
                Verdict::Warning,
                tr!(
                    "{regressions} pantallas fuera de orden",
                    "{regressions} screens out of order"
                ),
            )
            .times(regressions),
        );
    }
    if let Some(duration) = media_duration.filter(|d| *d > 60.0) {
        if last_time > duration + 30.0 {
            issues.push(
                Issue::new(
                    IssueKind::SubtitleOutOfRange,
                    Verdict::Warning,
                    tr_str!(
                        "Pantallas después del final del vídeo",
                        "Screens after the end of the video"
                    ),
                )
                .at(duration, Some(last_time)),
            );
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRT: &str =
        "1\n00:00:01,000 --> 00:00:02,000\nHola\n\n2\n00:00:03,000 --> 00:00:04,500\nAdiós\n";

    #[test]
    fn healthy_srt_has_no_issues() {
        assert!(check_text(SRT.as_bytes(), "srt", Some(120.0)).is_empty());
    }

    #[test]
    fn empty_and_out_of_range_subtitles_are_flagged() {
        let empty = check_text(b"  \n ", "srt", None);
        assert_eq!(empty[0].kind, IssueKind::SubtitleEmpty);

        let late = "1\n00:50:00,000 --> 00:50:02,000\nTarde\n\n2\n00:51:00,000 --> 00:51:02,000\nMás tarde\n";
        let issues = check_text(late.as_bytes(), "srt", Some(600.0));
        assert!(issues
            .iter()
            .any(|i| i.kind == IssueKind::SubtitleOutOfRange && i.severity == Verdict::Damaged));
    }

    #[test]
    fn subtitle_issues_in_english() {
        crate::i18n::tests::english();
        let empty = check_text(b"  \n ", "srt", None);
        assert_eq!(empty[0].detail, "The subtitle is empty");
    }

    fn segment(pts: u32, kind: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = b"PG".to_vec();
        out.extend(pts.to_be_bytes());
        out.extend(0u32.to_be_bytes());
        out.push(kind);
        out.extend((payload.len() as u16).to_be_bytes());
        out.extend(payload);
        out
    }

    #[test]
    fn walks_pgs_segments_and_finds_breakage() {
        let mut sup = segment(90_000, 0x16, &[0; 11]);
        sup.extend(segment(90_000, 0x80, &[]));
        sup.extend(segment(180_000, 0x16, &[0; 11]));
        sup.extend(segment(180_000, 0x80, &[]));
        assert!(check_pgs(&sup, Some(100.0)).is_empty());

        let mut broken = sup.clone();
        broken.extend(b"XX garbage that is not a segment");
        let issues = check_pgs(&broken, None);
        assert!(issues
            .iter()
            .any(|i| i.kind == IssueKind::SubtitleStructure));
    }
}
