//! Pase de decodificación con ffmpeg: errores de imagen y sonido, con el momento
//! aproximado en que aparecen (por la salida de progreso).
//!
//! Formatos de mensaje de ffmpeg 7/8 que se reconocen:
//! - `[h264 @ 0x…] Invalid NAL unit size…` → el decodificador de ese códec.
//! - `[vist#0:0/h264 @ 0x…] [dec:h264 @ 0x…] Error submitting packet…` → pista 0.
//! - `[in#0/matroska,webm @ 0x…] …` → el lector del contenedor (lo cuenta la línea de tiempo).
//! - `[null @ 0x…] …`, `[out#0/…]`, `[vost#…]` → la salida descartada: se ignoran.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use tauri::AppHandle;

use crate::infra::ffmpeg::parse_out_time_us;
use crate::integrity::model::{Issue, IssueKind, Verdict};
use crate::integrity::process::{run_streaming, Line, CANCELLED};
use crate::integrity::timeline::{StreamDesc, StreamKind};

#[derive(Debug, Clone)]
pub(crate) enum DecodeMode {
    /// Todo el archivo. `light`: salta fotogramas no referenciados y el filtro de
    /// desbloqueo (lo dañado en ellos no se propaga). `crc`: comprueba los CRC del audio.
    Full { light: bool, crc: bool },
    /// Ventanas `(inicio, duración)` repartidas por el archivo.
    Windows(Vec<(f64, f64)>),
}

pub(crate) struct DecodeOutcome {
    pub issues: Vec<Issue>,
    /// Hasta dónde llegó (segundos de reproducción).
    pub reached: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    Stream(u32),
    Container,
}

#[derive(Debug, Clone)]
pub(crate) struct ErrorEvent {
    pub target: Target,
    pub at: f64,
    pub message: String,
    pub count: u32,
}

/// Qué dice una línea de error de ffmpeg/ffprobe.
#[derive(Debug, PartialEq)]
pub(crate) enum Parsed {
    /// Sin interés (salida descartada, avisos inocuos).
    Ignore,
    /// `Last message repeated N times`.
    Repeat(u32),
    Error {
        target: Target,
        message: String,
    },
}

/// Mensajes que no indican daño.
const BENIGN: &[&str] = &[
    "deprecated pixel format",
    "number of reference frames",
    "frame size changed",
    "application provided invalid, non monotonically",
    "non-monotonic dts",
    "could not update timestamps",
    "too many packets buffered",
    "estimating duration from bitrate",
];

/// Mensajes normales al empezar a decodificar a mitad de un GOP abierto.
const START_NOISE: &[&str] = &[
    "missing reference",
    "reference picture missing",
    "mmco: unref short failure",
    "could not find ref with poc",
    "co located pocs unavailable",
    "non-existing pps",
    "non-existing sps",
    "no frame!",
    "decode_slice_header error",
    "illegal short term buffer state",
    "first frame is no keyframe",
];

/// Mensajes que por sí solos ya son imagen rota.
const STRONG_VIDEO: &[&str] = &[
    "concealing",
    "error while decoding mb",
    "invalid nal unit size",
    "missing picture in access unit",
    "error splitting the input into nal units",
    "corrupt",
    "cabac decode",
    "out of range",
    "invalid data found",
];

/// Separa los prefijos `[nombre @ 0x…]` del mensaje.
fn split_prefixes(line: &str) -> (Vec<&str>, &str) {
    let mut names = Vec::new();
    let mut rest = line.trim_start();
    while let Some(after) = rest.strip_prefix('[') {
        let Some(end) = after.find(']') else {
            break;
        };
        let inner = &after[..end];
        names.push(inner.split(" @ ").next().unwrap_or(inner).trim());
        rest = after[end + 1..].trim_start();
    }
    (names, rest)
}

/// `vist#0:3/h264` o `Error while decoding stream #0:3` → 3.
fn stream_from_hash(text: &str) -> Option<u32> {
    let pos = text.find('#')?;
    let after = &text[pos + 1..];
    let (_, stream) = after.split_once(':')?;
    let digits: String = stream.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

/// Nombres de decodificador que no coinciden con el `codec_name` de ffprobe.
fn decoder_matches(decoder: &str, codec: &str) -> bool {
    if decoder == codec {
        return true;
    }
    matches!(
        (codec, decoder),
        ("dts", "dca")
            | ("mp3", "mp3float")
            | ("ac3", "ac3_fixed")
            | ("aac", "aac_fixed")
            | ("av1", "libdav1d")
            | ("opus", "libopus")
            | ("vorbis", "libvorbis")
            | ("vp9", "libvpx-vp9")
            | ("vp8", "libvpx")
    ) || (codec == "mp2" && decoder == "mp2float")
}

pub(crate) fn parse_error_line(line: &str, streams: &[(StreamDesc, String)]) -> Parsed {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Parsed::Ignore;
    }
    if let Some(rest) = trimmed.strip_prefix("Last message repeated ") {
        let n: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        return n.parse().map(Parsed::Repeat).unwrap_or(Parsed::Ignore);
    }
    let lower = trimmed.to_ascii_lowercase();
    if BENIGN.iter().any(|b| lower.contains(b)) {
        return Parsed::Ignore;
    }
    let (names, message) = split_prefixes(trimmed);
    let message = message.to_string();
    let Some(first) = names.first() else {
        // Sin prefijo: mensajes de ffmpeg con `#0:N`, o resúmenes finales.
        return match stream_from_hash(trimmed) {
            Some(index) if lower.contains("decod") => Parsed::Error {
                target: Target::Stream(index),
                message,
            },
            _ => Parsed::Ignore,
        };
    };
    if *first == "null"
        || first.starts_with("out#")
        || first.starts_with("vost#")
        || first.starts_with("aost#")
        || first.starts_with("sost#")
        || first.starts_with("Eval")
        || first.starts_with("AVIOContext")
    {
        return Parsed::Ignore;
    }
    if first.starts_with("in#") {
        return Parsed::Error {
            target: Target::Container,
            message,
        };
    }
    if first.contains('#') {
        return match stream_from_hash(first) {
            Some(index) => Parsed::Error {
                target: Target::Stream(index),
                message,
            },
            None => Parsed::Ignore,
        };
    }
    let name = first.trim_start_matches("dec:");
    if let Some((desc, _)) = streams
        .iter()
        .find(|(_, codec)| decoder_matches(name, codec))
    {
        return Parsed::Error {
            target: Target::Stream(desc.index),
            message,
        };
    }
    // Lectores de contenedor de ffprobe (`matroska,webm`, `mov,mp4,…`, `mpegts`…).
    Parsed::Error {
        target: Target::Container,
        message,
    }
}

/// Recoge eventos en orden, sumando los "Last message repeated".
#[derive(Default)]
pub(crate) struct EventLog {
    pub events: Vec<ErrorEvent>,
}

impl EventLog {
    pub(crate) fn push_line(&mut self, line: &str, at: f64, streams: &[(StreamDesc, String)]) {
        match parse_error_line(line, streams) {
            Parsed::Ignore => {}
            Parsed::Repeat(n) => {
                if let Some(last) = self.events.last_mut() {
                    last.count = last.count.saturating_add(n);
                }
            }
            Parsed::Error { target, message } => {
                // Un tope generoso: un archivo destrozado puede escupir millones de líneas.
                if self.events.len() < 20_000 {
                    self.events.push(ErrorEvent {
                        target,
                        at,
                        message,
                        count: 1,
                    });
                }
            }
        }
    }
}

fn label_for(target: Target, streams: &[(StreamDesc, String)]) -> (Option<StreamKind>, String) {
    match target {
        Target::Container => (None, tr!("contenedor", "container")),
        Target::Stream(index) => streams
            .iter()
            .find(|(desc, _)| desc.index == index)
            .map(|(desc, _)| (Some(desc.kind), desc.label.clone()))
            .unwrap_or_else(|| (None, tr!("pista {index}", "track {index}"))),
    }
}

fn short(message: &str) -> String {
    let message = message.trim();
    if message.chars().count() <= 90 {
        return message.to_string();
    }
    let cut: String = message.chars().take(87).collect();
    format!("{cut}…")
}

/// Convierte eventos en problemas: agrupa por pista y zona, y descarta el ruido de arranque.
/// `starts` son los segundos donde empezó a decodificar (0 o el inicio de cada ventana).
pub(crate) fn events_to_issues(
    events: &[ErrorEvent],
    streams: &[(StreamDesc, String)],
    starts: &[f64],
) -> Vec<Issue> {
    struct Zone {
        target: Target,
        start: f64,
        end: f64,
        count: u32,
        strong: bool,
        sample: String,
    }
    let mut zones: Vec<Zone> = Vec::new();
    for event in events {
        let lower = event.message.to_ascii_lowercase();
        let near_start = starts
            .iter()
            .any(|s| event.at >= *s - 0.01 && event.at <= *s + 1.5);
        if near_start && START_NOISE.iter().any(|n| lower.contains(n)) {
            continue;
        }
        let strong = STRONG_VIDEO.iter().any(|s| lower.contains(s));
        if let Some(zone) = zones
            .iter_mut()
            .rev()
            .find(|z| z.target == event.target && event.at - z.end <= 4.0)
        {
            zone.end = zone.end.max(event.at);
            zone.count = zone.count.saturating_add(event.count);
            zone.strong |= strong;
            continue;
        }
        zones.push(Zone {
            target: event.target,
            start: event.at,
            end: event.at,
            count: event.count,
            strong,
            sample: event.message.clone(),
        });
    }

    zones
        .into_iter()
        .map(|zone| {
            let (kind, label) = label_for(zone.target, streams);
            let (severity, what) = match kind {
                Some(StreamKind::Video) => (
                    if zone.strong || zone.count >= 2 {
                        Verdict::Damaged
                    } else {
                        Verdict::Warning
                    },
                    tr!(
                        "Imagen con errores en el {label}",
                        "Picture errors in the {label}"
                    ),
                ),
                Some(StreamKind::Audio) => (
                    if zone.count >= 3 {
                        Verdict::Damaged
                    } else {
                        Verdict::Warning
                    },
                    tr!(
                        "Sonido con errores en el {label}",
                        "Sound errors in the {label}"
                    ),
                ),
                None => (
                    if zone.count >= 3 {
                        Verdict::Damaged
                    } else {
                        Verdict::Warning
                    },
                    tr!("Estructura del archivo dañada", "Damaged file structure"),
                ),
            };
            let issue_kind = if zone.target == Target::Container {
                IssueKind::ContainerErrors
            } else {
                IssueKind::DecodeErrors
            };
            let end = (zone.end > zone.start + 0.5).then_some(zone.end);
            Issue::new(
                issue_kind,
                severity,
                tr!("{what} («{}»)", "{what} (“{}”)", short(&zone.sample)),
            )
            .on(label)
            .at(zone.start, end)
            .times(zone.count)
        })
        .collect()
}

fn base_args() -> Vec<String> {
    [
        "-hide_banner",
        "-nostdin",
        "-nostats",
        "-loglevel",
        "error",
        "-progress",
        "pipe:1",
        "-stats_period",
        "0.2",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

fn output_args() -> Vec<String> {
    // `V` (mayúscula): vídeo sin carátulas ni miniaturas.
    [
        "-map",
        "0:V?",
        "-map",
        "0:a?",
        "-max_muxing_queue_size",
        "9999",
        "-f",
        "null",
        "-",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

/// Una pasada de ffmpeg: recoge errores con su momento (desplazado `offset` segundos).
async fn run_pass(
    app: &AppHandle,
    args: Vec<String>,
    offset: f64,
    streams: &[(StreamDesc, String)],
    cancelled: &AtomicBool,
    log: &mut EventLog,
    mut on_time: impl FnMut(f64),
) -> Result<(i32, f64, Option<String>), String> {
    let mut current = offset;
    let mut last_error: Option<String> = None;
    let code = run_streaming(app, "ffmpeg", args, cancelled, |line| match line {
        Line::Out(text) => {
            if let Some(us) = parse_out_time_us(text).filter(|us| *us >= 0) {
                current = offset + us as f64 / 1_000_000.0;
                on_time(current);
            }
        }
        Line::Err(text) => {
            last_error = Some(text.to_string());
            log.push_line(text, current, streams);
        }
    })
    .await?;
    Ok((code, current, last_error))
}

pub(crate) async fn decode_scan(
    app: &AppHandle,
    path: &Path,
    mode: &DecodeMode,
    threads: usize,
    streams: &[(StreamDesc, String)],
    duration: Option<f64>,
    cancelled: &AtomicBool,
    progress: &(dyn Fn(f64) + Send + Sync),
) -> Result<DecodeOutcome, String> {
    let input = path.to_string_lossy().into_owned();
    let mut log = EventLog::default();
    let mut issues = Vec::new();
    let threads = threads.max(1).to_string();
    match mode {
        DecodeMode::Full { light, crc } => {
            let mut args = base_args();
            args.extend(["-threads".into(), threads]);
            if *light {
                args.extend([
                    "-skip_frame:v".into(),
                    "noref".into(),
                    "-skip_loop_filter:v".into(),
                    "all".into(),
                ]);
            }
            if *crc {
                args.extend(["-err_detect:a".into(), "crccheck".into()]);
            }
            args.extend(["-i".into(), input]);
            args.extend(output_args());
            let total = duration.filter(|d| *d > 0.0);
            let (code, reached, last_error) =
                run_pass(app, args, 0.0, streams, cancelled, &mut log, |t| {
                    if let Some(total) = total {
                        progress((t / total).clamp(0.0, 1.0));
                    }
                })
                .await?;
            issues.extend(events_to_issues(&log.events, streams, &[0.0]));
            if code != 0 {
                issues.push(stopped_issue(reached, duration, last_error));
            }
            Ok(DecodeOutcome { issues, reached })
        }
        DecodeMode::Windows(windows) => {
            let mut reached = 0.0f64;
            let starts: Vec<f64> = windows.iter().map(|(s, _)| *s).collect();
            for (i, (start, len)) in windows.iter().enumerate() {
                if cancelled.load(std::sync::atomic::Ordering::SeqCst) {
                    return Err(CANCELLED.into());
                }
                let mut args = base_args();
                args.extend(["-threads".into(), threads.clone()]);
                if *start > 0.0 {
                    args.extend(["-ss".into(), format!("{start:.3}")]);
                }
                args.extend(["-t".into(), format!("{len:.3}"), "-i".into(), input.clone()]);
                args.extend(output_args());
                let (code, at, last_error) =
                    run_pass(app, args, *start, streams, cancelled, &mut log, |_| {}).await?;
                reached = reached.max(at);
                if code != 0 {
                    issues.push(stopped_issue(at, Some(start + len), last_error));
                }
                progress((i + 1) as f64 / windows.len().max(1) as f64);
            }
            issues.extend(events_to_issues(&log.events, streams, &starts));
            Ok(DecodeOutcome { issues, reached })
        }
    }
}

fn stopped_issue(reached: f64, duration: Option<f64>, last_error: Option<String>) -> Issue {
    let why = last_error.map(|e| short(&e)).unwrap_or_default();
    if reached < 0.5 {
        return Issue::new(
            IssueKind::Unreadable,
            Verdict::Unreadable,
            tr!("No se puede decodificar: {why}", "Can't decode it: {why}"),
        );
    }
    let severity = match duration {
        Some(total) if reached + 5.0 < total => Verdict::Damaged,
        _ => Verdict::Warning,
    };
    Issue::new(
        IssueKind::DecodeErrors,
        severity,
        tr!(
            "La decodificación se paró: {why}",
            "Decoding stopped: {why}"
        ),
    )
    .at(reached, None)
}

/// Ventanas repartidas: el principio, el final y el resto espaciado.
pub(crate) fn sample_windows(duration: f64) -> Vec<(f64, f64)> {
    const LEN: f64 = 4.0;
    if duration <= LEN * 6.0 {
        return vec![(0.0, duration.max(LEN))];
    }
    let count = ((duration / 150.0).round() as usize).clamp(6, 16);
    let last = (duration - LEN - 1.0).max(0.0);
    (0..count)
        .map(|i| {
            let start = last * i as f64 / (count - 1) as f64;
            ((start * 1000.0).round() / 1000.0, LEN)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn streams() -> Vec<(StreamDesc, String)> {
        vec![
            (
                StreamDesc {
                    index: 0,
                    kind: StreamKind::Video,
                    label: "vídeo".into(),
                },
                "h264".into(),
            ),
            (
                StreamDesc {
                    index: 1,
                    kind: StreamKind::Audio,
                    label: "audio 1 (spa)".into(),
                },
                "dts".into(),
            ),
            (
                StreamDesc {
                    index: 2,
                    kind: StreamKind::Audio,
                    label: "audio 2 (eng)".into(),
                },
                "aac".into(),
            ),
        ]
    }

    #[test]
    fn recognises_ffmpeg_8_prefixes() {
        let s = streams();
        assert_eq!(
            parse_error_line(
                "[aist#0:2/aac @ 000001] [dec:aac @ 0002] Error submitting packet to decoder: Invalid data",
                &s
            ),
            Parsed::Error {
                target: Target::Stream(2),
                message: "Error submitting packet to decoder: Invalid data".into()
            }
        );
        assert_eq!(
            parse_error_line("[h264 @ 0000020a] Invalid NAL unit size (12 > 5).", &s),
            Parsed::Error {
                target: Target::Stream(0),
                message: "Invalid NAL unit size (12 > 5).".into()
            }
        );
        assert!(matches!(
            parse_error_line("[dca @ 01] frame sync error", &s),
            Parsed::Error {
                target: Target::Stream(1),
                ..
            }
        ));
        assert!(matches!(
            parse_error_line("[in#0/matroska,webm @ 01] File ended prematurely", &s),
            Parsed::Error {
                target: Target::Container,
                ..
            }
        ));
        assert_eq!(
            parse_error_line(
                "[null @ 01] Application provided invalid, non monotonically increasing dts to muxer",
                &s
            ),
            Parsed::Ignore
        );
        assert_eq!(
            parse_error_line("    Last message repeated 7 times", &s),
            Parsed::Repeat(7)
        );
        assert_eq!(
            parse_error_line("[h264 @ 01] deprecated pixel format used", &s),
            Parsed::Ignore
        );
    }

    #[test]
    fn groups_errors_by_zone_and_skips_window_start_noise() {
        let s = streams();
        let mut log = EventLog::default();
        // Ruido de arranque al empezar la ventana de 60 s: no cuenta.
        log.push_line(
            "[h264 @ 1] Missing reference picture, default is 0",
            60.2,
            &s,
        );
        log.push_line("[h264 @ 1] mmco: unref short failure", 60.4, &s);
        // Daño de verdad a los 75 s.
        log.push_line("[h264 @ 1] Invalid NAL unit size (5 > 3).", 75.0, &s);
        log.push_line("    Last message repeated 4 times", 75.0, &s);
        log.push_line("[h264 @ 1] missing picture in access unit", 76.5, &s);
        // Un error suelto de audio: aviso.
        log.push_line("[aac @ 1] channel element 0.0 is not allocated", 90.0, &s);
        let issues = events_to_issues(&log.events, &s, &[0.0, 60.0]);
        assert_eq!(issues.len(), 2, "{issues:?}");
        assert_eq!(issues[0].severity, Verdict::Damaged);
        assert_eq!(issues[0].count, 6);
        assert_eq!(issues[0].stream.as_deref(), Some("vídeo"));
        assert_eq!(issues[1].severity, Verdict::Warning);
        assert_eq!(issues[1].stream.as_deref(), Some("audio 2 (eng)"));
    }

    #[test]
    fn issues_in_english() {
        crate::i18n::tests::english();
        let s = streams();
        let mut log = EventLog::default();
        log.push_line("[in#0/matroska,webm @ 01] File ended prematurely", 10.0, &s);
        let issues = events_to_issues(&log.events, &s, &[0.0]);
        assert_eq!(
            issues[0].detail,
            "Damaged file structure (“File ended prematurely”)"
        );
        assert_eq!(issues[0].stream.as_deref(), Some("container"));
    }

    #[test]
    fn windows_cover_start_and_end() {
        let w = sample_windows(2700.0);
        assert_eq!(w.len(), 16);
        assert_eq!(w[0].0, 0.0);
        assert!(w.last().unwrap().0 + w.last().unwrap().1 <= 2700.0);
        assert_eq!(sample_windows(10.0), vec![(0.0, 10.0)]);
    }
}
