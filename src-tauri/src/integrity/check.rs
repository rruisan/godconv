//! Comprobación de un archivo: elige los pases según el tipo y la profundidad, y junta
//! lo que encuentra cada uno en un informe.
//!
//! 1. **Contenedor** (ffprobe): ¿abre?, ¿qué pistas tiene?, ¿cuánto dura?
//! 2. **Línea de tiempo**: todos los paquetes del archivo, sin decodificar (va a la
//!    velocidad del disco). Encuentra trozos repetidos, huecos, cortes y la estructura rota.
//! 3. **Decodificación** (ffmpeg): imagen y sonido de verdad, entero o por muestras.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use tauri::AppHandle;

use crate::infra::sidecar::run_capture;
use crate::infra::throttle::{cpu_budget, take_turn};
use crate::integrity::cache;
use crate::integrity::decode::{decode_scan, sample_windows, DecodeMode, EventLog, Target};
use crate::integrity::model::{
    summarize, worst, Depth, FileKind, IntegrityReport, Issue, IssueKind, Verdict, MAX_ISSUES,
};
use crate::integrity::process::{run_streaming, Line, CANCELLED};
use crate::integrity::subcheck::{check_pgs, check_text, is_vobsub, CHECKED_SUB_EXT};
use crate::integrity::timeline::{parse_packet_line, StreamDesc, StreamKind, TimelineAnalyzer};
use crate::probe::ext_of;

/// Qué se espera del archivo.
#[derive(Debug, Clone, Default)]
pub struct CheckOptions {
    pub depth: Depth,
    /// Tamaño esperado (el del torrent, por ejemplo).
    pub expected_size: Option<u64>,
    /// Duración del vídeo al que pertenece (subtítulos y pistas extraídas).
    pub expected_duration: Option<f64>,
    /// No usar la caché.
    pub force: bool,
}

/// Avance: etapa y porcentaje opcional.
pub type ProgressFn<'a> = &'a (dyn Fn(&str, Option<u32>) + Send + Sync);

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn kind_of_path(path: &Path) -> FileKind {
    let ext = ext_of(path);
    if CHECKED_SUB_EXT.contains(&ext.as_str()) || ext == "idx" || ext == "mks" {
        FileKind::Subtitle
    } else if crate::probe::is_video_path(path) {
        FileKind::Video
    } else if crate::probe::is_audio_path(path) {
        FileKind::Audio
    } else {
        FileKind::Other
    }
}

fn finish(
    path: &Path,
    kind: FileKind,
    depth: Depth,
    duration: Option<f64>,
    mut issues: Vec<Issue>,
    started: Instant,
) -> IntegrityReport {
    issues.sort_by(|a, b| {
        b.severity.cmp(&a.severity).then(
            a.at_secs
                .unwrap_or(f64::MAX)
                .total_cmp(&b.at_secs.unwrap_or(f64::MAX)),
        )
    });
    issues.truncate(MAX_ISSUES);
    let verdict = worst(&issues);
    IntegrityReport {
        path: path.to_string_lossy().into_owned(),
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        kind,
        verdict,
        depth,
        duration_secs: duration,
        size: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
        summary: summarize(verdict, &issues),
        issues,
        checked_at: now_secs(),
        elapsed_ms: started.elapsed().as_millis() as u64,
    }
}

/// Comprueba un archivo. Solo falla si se cancela.
pub async fn check_file(
    app: &AppHandle,
    path: &Path,
    opts: &CheckOptions,
    cancelled: &AtomicBool,
    progress: ProgressFn<'_>,
) -> Result<IntegrityReport, String> {
    let started = Instant::now();
    let kind = kind_of_path(path);
    let meta = match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => meta,
        _ => {
            let issue = Issue::new(
                IssueKind::Unreadable,
                Verdict::Unreadable,
                tr_str!(
                    "El archivo no está en su sitio",
                    "The file isn't where it should be"
                ),
            );
            return Ok(finish(path, kind, opts.depth, None, vec![issue], started));
        }
    };
    let mut early = Vec::new();
    if let Some(expected) = opts.expected_size.filter(|s| *s > 0) {
        if meta.len() != expected {
            early.push(
                Issue::new(
                    IssueKind::SizeMismatch,
                    Verdict::Damaged,
                    tr!(
                        "Mide {} bytes y debería medir {}",
                        "It's {} bytes and should be {}",
                        meta.len(),
                        expected
                    ),
                )
                .times(1),
            );
        }
    }
    if meta.len() == 0 {
        early.push(Issue::new(
            IssueKind::Unreadable,
            Verdict::Unreadable,
            tr_str!("El archivo está vacío", "The file is empty"),
        ));
        return Ok(finish(path, kind, opts.depth, None, early, started));
    }

    if kind == FileKind::Subtitle {
        let ext = ext_of(path);
        if ext != "idx" && ext != "mks" {
            progress(
                tr_str!("Leyendo el subtítulo", "Reading the subtitle"),
                None,
            );
            let bytes = std::fs::read(path).unwrap_or_default();
            if !(ext == "sub" && is_vobsub(&bytes)) {
                let mut issues = early;
                issues.extend(if ext == "sup" {
                    check_pgs(&bytes, opts.expected_duration)
                } else {
                    check_text(&bytes, &ext, opts.expected_duration)
                });
                return Ok(finish(path, kind, opts.depth, None, issues, started));
            }
        }
    }

    if !opts.force && opts.expected_duration.is_none() {
        if let Some(hit) = cache::lookup(path, opts.depth) {
            return Ok(hit);
        }
    }

    let report = check_media(app, path, kind, opts, early, cancelled, progress, started).await?;
    if opts.expected_duration.is_none() {
        cache::store(path, &report);
    }
    Ok(report)
}

struct Probed {
    format_name: String,
    duration: Option<f64>,
    streams: Vec<(StreamDesc, String)>,
    subtitle_streams: usize,
}

fn parse_probe(stdout: &[u8]) -> Probed {
    let json: Value = serde_json::from_slice(stdout).unwrap_or(Value::Null);
    let format = json.get("format").cloned().unwrap_or(Value::Null);
    let num = |v: Option<&Value>| {
        v.and_then(|v| v.as_str())
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|d| d.is_finite() && *d > 0.0)
    };
    let raw = json
        .get("streams")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut duration = num(format.get("duration"));
    let mut videos = Vec::new();
    let mut audios = Vec::new();
    let mut subtitle_streams = 0;
    for stream in &raw {
        let index = stream.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        let codec = stream
            .get("codec_name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let attached = stream
            .get("disposition")
            .and_then(|d| d.get("attached_pic"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            == 1;
        let lang = stream
            .get("tags")
            .and_then(|t| t.get("language").or_else(|| t.get("LANGUAGE")))
            .and_then(|v| v.as_str())
            .filter(|l| !l.is_empty() && *l != "und")
            .map(str::to_string);
        if duration.is_none() {
            duration = num(stream.get("duration"));
        }
        match stream.get("codec_type").and_then(|v| v.as_str()) {
            Some("video") if !attached && !codec.is_empty() => videos.push((index, codec, lang)),
            Some("audio") if !codec.is_empty() => audios.push((index, codec, lang)),
            Some("subtitle") => subtitle_streams += 1,
            _ => {}
        }
    }
    let mut streams = Vec::new();
    let multi_video = videos.len() > 1;
    for (n, (index, codec, _)) in videos.into_iter().enumerate() {
        let label = if multi_video {
            tr!("vídeo {}", "video {}", n + 1)
        } else {
            tr_str!("vídeo", "video").into()
        };
        streams.push((
            StreamDesc {
                index,
                kind: StreamKind::Video,
                label,
            },
            codec,
        ));
    }
    let multi_audio = audios.len() > 1;
    for (n, (index, codec, lang)) in audios.into_iter().enumerate() {
        let mut label = if multi_audio {
            format!("audio {}", n + 1)
        } else {
            "audio".into()
        };
        if let Some(lang) = lang {
            label.push_str(&format!(" ({lang})"));
        }
        streams.push((
            StreamDesc {
                index,
                kind: StreamKind::Audio,
                label,
            },
            codec,
        ));
    }
    Probed {
        format_name: format
            .get("format_name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        duration,
        streams,
        subtitle_streams,
    }
}

/// Un hueco en todas las pistas a la vez es un trozo de archivo perdido, no una pausa.
fn escalate_simultaneous(issues: &mut [Issue], primary_streams: usize) {
    if primary_streams < 2 {
        return;
    }
    let gaps: Vec<(f64, String)> = issues
        .iter()
        .filter(|i| {
            matches!(
                i.kind,
                IssueKind::TimestampGap | IssueKind::TimestampRegression
            )
        })
        .filter_map(|i| Some((i.at_secs?, i.stream.clone().unwrap_or_default())))
        .collect();
    for issue in issues.iter_mut() {
        if !matches!(
            issue.kind,
            IssueKind::TimestampGap | IssueKind::TimestampRegression
        ) || issue.severity >= Verdict::Damaged
        {
            continue;
        }
        let Some(at) = issue.at_secs else {
            continue;
        };
        let mut together: Vec<&String> = gaps
            .iter()
            .filter(|(t, _)| (t - at).abs() <= 1.5)
            .map(|(_, s)| s)
            .collect();
        together.sort();
        together.dedup();
        if together.len() >= primary_streams {
            issue.severity = Verdict::Damaged;
            issue.detail.push_str(tr_str!(
                " — falta ese trozo en todas las pistas",
                " — that chunk is missing from every track"
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn check_media(
    app: &AppHandle,
    path: &Path,
    kind: FileKind,
    opts: &CheckOptions,
    mut issues: Vec<Issue>,
    cancelled: &AtomicBool,
    progress: ProgressFn<'_>,
    started: Instant,
) -> Result<IntegrityReport, String> {
    let input = path.to_string_lossy().into_owned();
    progress(tr_str!("Abriendo el archivo", "Opening the file"), None);
    let probe_args = vec![
        "-v".into(),
        "error".into(),
        "-print_format".into(),
        "json".into(),
        "-show_format".into(),
        "-show_streams".into(),
        input.clone(),
    ];
    let (stdout, stderr, code) = run_capture(app, "ffprobe", probe_args).await?;
    if code != 0 || stdout.is_empty() {
        let err = String::from_utf8_lossy(&stderr).trim().to_string();
        issues.push(Issue::new(
            IssueKind::Unreadable,
            Verdict::Unreadable,
            if err.is_empty() {
                tr!(
                    "No se puede abrir: no parece un archivo multimedia válido",
                    "Can't open it: it doesn't look like a valid media file"
                )
            } else {
                tr!(
                    "No se puede abrir: {}",
                    "Can't open it: {}",
                    err.lines().last().unwrap_or(&err)
                )
            },
        ));
        return Ok(finish(path, kind, opts.depth, None, issues, started));
    }
    let probed = parse_probe(&stdout);
    let duration = probed.duration;
    if probed.streams.is_empty() {
        if probed.subtitle_streams > 0 {
            // Contenedor solo de subtítulos (.mks, VobSub): con abrir basta.
            return Ok(finish(
                path,
                FileKind::Subtitle,
                opts.depth,
                duration,
                issues,
                started,
            ));
        }
        issues.push(Issue::new(
            IssueKind::NoStreams,
            Verdict::Unreadable,
            tr_str!(
                "No tiene pistas de vídeo ni de audio",
                "It has no video or audio tracks"
            ),
        ));
        return Ok(finish(path, kind, opts.depth, duration, issues, started));
    }
    let has_video = probed
        .streams
        .iter()
        .any(|(d, _)| d.kind == StreamKind::Video);
    let kind = if has_video {
        FileKind::Video
    } else {
        FileKind::Audio
    };
    let threads = if has_video { cpu_budget() } else { 1 };

    let turn = take_turn(path, threads, cancelled, |why| progress(why, None)).await;
    let Some(_turn) = turn else {
        return Err(CANCELLED.into());
    };

    // 2. Línea de tiempo de los paquetes.
    let structure_stage = tr_str!("Revisando la estructura", "Checking the structure");
    progress(structure_stage, Some(0));
    let descs: Vec<StreamDesc> = probed.streams.iter().map(|(d, _)| d.clone()).collect();
    let mut analyzer = TimelineAnalyzer::new(descs, &probed.format_name);
    let mut parser_log = EventLog::default();
    let mut last_pct = 0u32;
    let packet_args = vec![
        "-v".into(),
        "error".into(),
        "-show_entries".into(),
        "packet=stream_index,pts_time,dts_time,duration_time,size,flags".into(),
        "-of".into(),
        "compact=p=0".into(),
        input.clone(),
    ];
    let streams = &probed.streams;
    let code = run_streaming(app, "ffprobe", packet_args, cancelled, |line| match line {
        Line::Out(text) => {
            if let Some(packet) = parse_packet_line(text) {
                analyzer.push(&packet);
                if let Some(total) = duration {
                    let pct = ((analyzer.last_time / total) * 100.0).clamp(0.0, 99.0) as u32;
                    if pct != last_pct {
                        last_pct = pct;
                        progress(structure_stage, Some(pct));
                    }
                }
            }
        }
        Line::Err(text) => {
            let at = analyzer.last_time;
            parser_log.push_line(text, at, streams);
        }
    })
    .await?;
    if code != 0 {
        issues.push(Issue::new(
            IssueKind::ContainerErrors,
            Verdict::Warning,
            tr_str!(
                "El lector del contenedor terminó con error",
                "The container reader ended with an error"
            ),
        ));
    }
    let mut timeline_issues = analyzer.finish(duration);
    let primary = streams.len();
    escalate_simultaneous(&mut timeline_issues, primary);
    issues.extend(timeline_issues);
    // Del pase de paquetes cuentan los errores del contenedor; los del analizador de cada
    // códec solo si no se va a decodificar entero (si no, saldrían dos veces).
    let keep_codec_errors = opts.depth == Depth::Quick && has_video;
    let events: Vec<_> = parser_log
        .events
        .into_iter()
        .filter(|e| keep_codec_errors || e.target == Target::Container)
        .collect();
    issues.extend(crate::integrity::decode::events_to_issues(
        &events,
        streams,
        &[0.0],
    ));

    // 3. Decodificación.
    let mode = match (has_video, opts.depth, duration) {
        (false, depth, _) => DecodeMode::Full {
            light: false,
            crc: depth >= Depth::Standard,
        },
        (true, Depth::Quick, Some(total)) => DecodeMode::Windows(sample_windows(total)),
        (true, Depth::Quick, None) | (true, Depth::Standard, _) => DecodeMode::Full {
            light: true,
            crc: true,
        },
        (true, Depth::Thorough, _) => DecodeMode::Full {
            light: false,
            crc: true,
        },
    };
    let stage = match &mode {
        DecodeMode::Windows(_) => tr_str!("Decodificando muestras", "Decoding samples"),
        DecodeMode::Full { light: true, .. } => tr_str!(
            "Decodificando la imagen y el sonido",
            "Decoding picture and sound"
        ),
        DecodeMode::Full { .. } => {
            tr_str!("Decodificando cada fotograma", "Decoding every frame")
        }
    };
    progress(stage, Some(0));
    let on_decode =
        |fraction: f64| progress(stage, Some((fraction * 100.0).clamp(0.0, 99.0) as u32));
    let outcome = decode_scan(
        app, path, &mode, threads, streams, duration, cancelled, &on_decode,
    )
    .await?;
    issues.extend(outcome.issues);

    // Una pista que se corta ya la avisa la línea de tiempo; si el demuxer no lo vio
    // (cabecera sin duración), lo dice hasta dónde llegó la decodificación completa.
    if matches!(mode, DecodeMode::Full { .. })
        && !issues.iter().any(|i| i.kind == IssueKind::Truncated)
    {
        if let Some(total) = duration {
            let allowed = (total * 0.03).max(5.0);
            if total > 30.0 && outcome.reached > 1.0 && outcome.reached + allowed < total {
                issues.push(
                    Issue::new(
                        IssueKind::Truncated,
                        Verdict::Damaged,
                        tr!(
                            "Solo se pudo reproducir hasta {} de {}",
                            "It only played up to {} of {}",
                            crate::integrity::model::clock(outcome.reached),
                            crate::integrity::model::clock(total)
                        ),
                    )
                    .at(outcome.reached, Some(total)),
                );
            }
        }
    }
    Ok(finish(path, kind, opts.depth, duration, issues, started))
}

/// Añade al informe si la duración se aparta de la esperada (pistas extraídas, conversiones).
pub fn compare_duration(report: &mut IntegrityReport, expected: Option<f64>) {
    let (Some(expected), Some(actual)) = (expected.filter(|d| *d > 1.0), report.duration_secs)
    else {
        return;
    };
    let diff = (actual - expected).abs();
    if diff <= (expected * 0.01).max(1.0) {
        return;
    }
    let severity = if diff > (expected * 0.05).max(10.0) {
        Verdict::Damaged
    } else {
        Verdict::Warning
    };
    report.issues.push(Issue::new(
        IssueKind::DurationMismatch,
        severity,
        tr!(
            "Dura {} y el original {}",
            "Runs {}, the original {}",
            crate::integrity::model::clock(actual),
            crate::integrity::model::clock(expected)
        ),
    ));
    report.verdict = worst(&report.issues);
    report.summary = summarize(report.verdict, &report.issues);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_labels_streams_and_skips_cover_art() {
        let json = br#"{"format":{"format_name":"matroska,webm","duration":"120.5"},
          "streams":[
            {"index":0,"codec_type":"video","codec_name":"hevc","disposition":{"attached_pic":0}},
            {"index":1,"codec_type":"audio","codec_name":"eac3","tags":{"language":"spa"}},
            {"index":2,"codec_type":"audio","codec_name":"dts","tags":{"language":"eng"}},
            {"index":3,"codec_type":"subtitle","codec_name":"subrip"},
            {"index":4,"codec_type":"video","codec_name":"mjpeg","disposition":{"attached_pic":1}}
          ]}"#;
        let p = parse_probe(json);
        assert_eq!(p.duration, Some(120.5));
        assert_eq!(p.subtitle_streams, 1);
        let labels: Vec<_> = p.streams.iter().map(|(d, _)| d.label.as_str()).collect();
        assert_eq!(labels, vec!["vídeo", "audio 1 (spa)", "audio 2 (eng)"]);
    }

    #[test]
    fn probe_labels_streams_in_english() {
        crate::i18n::tests::english();
        let json = br#"{"format":{"duration":"60"},"streams":[
            {"index":0,"codec_type":"video","codec_name":"h264"},
            {"index":1,"codec_type":"audio","codec_name":"aac","tags":{"language":"eng"}}
          ]}"#;
        let p = parse_probe(json);
        let labels: Vec<_> = p.streams.iter().map(|(d, _)| d.label.as_str()).collect();
        assert_eq!(labels, vec!["video", "audio (eng)"]);
    }

    #[test]
    fn a_gap_in_every_stream_at_once_is_damage() {
        let gap = |stream: &str, at: f64| {
            Issue::new(IssueKind::TimestampGap, Verdict::Warning, "hueco")
                .on(stream)
                .at(at, None)
        };
        let mut issues = vec![gap("vídeo", 59.6), gap("audio", 59.5), gap("vídeo", 300.0)];
        escalate_simultaneous(&mut issues, 2);
        assert_eq!(issues[0].severity, Verdict::Damaged);
        assert_eq!(issues[1].severity, Verdict::Damaged);
        assert_eq!(issues[2].severity, Verdict::Warning);
    }

    #[test]
    fn duration_mismatch_is_graded() {
        let mut report = finish(
            Path::new("x.m4a"),
            FileKind::Audio,
            Depth::Standard,
            Some(100.0),
            Vec::new(),
            Instant::now(),
        );
        compare_duration(&mut report, Some(100.5));
        assert_eq!(report.verdict, Verdict::Ok);
        compare_duration(&mut report, Some(140.0));
        assert_eq!(report.verdict, Verdict::Damaged);
    }
}
