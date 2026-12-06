//! Análisis puro de la línea de tiempo de los paquetes de un contenedor.
//!
//! Recibe los paquetes en el orden en que los entrega el demuxer (lo que lee un
//! reproductor) y busca lo que se ve como vídeo roto aunque el archivo "abra":
//!
//! - **Regresiones**: las marcas de tiempo vuelven atrás. Es la huella de trozos de
//!   vídeo repetidos o solapados dentro del mismo archivo (datos escritos en la posición
//!   equivocada, uniones mal hechas…).
//! - **Huecos**: saltan hacia delante. Falta un trozo: congelados o saltos.
//! - **Paquetes corruptos** marcados por el propio contenedor.
//! - **Cortes**: una pista acaba mucho antes que el archivo.
//!
//! Se usa una "marca de agua" (el tiempo más alto visto) para tolerar el reordenado
//! normal de fotogramas B cuando solo hay PTS.

use crate::integrity::model::{Issue, IssueKind, Verdict};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StreamKind {
    Video,
    Audio,
}

#[derive(Debug, Clone)]
pub(crate) struct StreamDesc {
    pub index: u32,
    pub kind: StreamKind,
    /// `vídeo`, `audio 2 (spa)`…
    pub label: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Packet {
    pub stream: u32,
    pub pts: Option<f64>,
    pub dts: Option<f64>,
    pub duration: Option<f64>,
    pub size: u64,
    pub key: bool,
    pub corrupt: bool,
}

/// Lee una línea de `ffprobe -show_entries packet=… -of compact=p=0`
/// (`stream_index=0|pts_time=1.5|dts_time=N/A|duration_time=0.04|size=1234|flags=K__`).
pub(crate) fn parse_packet_line(line: &str) -> Option<Packet> {
    let mut packet = Packet::default();
    let mut has_stream = false;
    for field in line.trim().split('|') {
        let Some((key, value)) = field.split_once('=') else {
            continue;
        };
        let num = || value.parse::<f64>().ok().filter(|v| v.is_finite());
        match key {
            "stream_index" => {
                packet.stream = value.parse().ok()?;
                has_stream = true;
            }
            "pts_time" => packet.pts = num(),
            "dts_time" => packet.dts = num(),
            "duration_time" => packet.duration = num(),
            "size" => packet.size = value.parse().unwrap_or(0),
            "flags" => {
                packet.key = value.contains('K');
                packet.corrupt = value.contains('C');
            }
            _ => {}
        }
    }
    has_stream.then_some(packet)
}

/// Zona de problemas consecutivos que se informa como uno solo.
#[derive(Debug, Clone, Copy)]
struct Incident {
    start: f64,
    end: f64,
    count: u32,
    /// Lo más grave visto dentro (segundos de retroceso o de hueco).
    magnitude: f64,
}

/// Junta eventos separados por menos de `join` segundos.
#[derive(Debug, Default)]
struct Incidents {
    list: Vec<Incident>,
}

impl Incidents {
    fn push(&mut self, start: f64, end: f64, magnitude: f64, join: f64) {
        if let Some(last) = self.list.last_mut() {
            if start - last.end <= join {
                last.end = last.end.max(end);
                last.count += 1;
                last.magnitude = last.magnitude.max(magnitude);
                return;
            }
        }
        self.list.push(Incident {
            start,
            end,
            count: 1,
            magnitude,
        });
    }
}

#[derive(Debug)]
struct StreamState {
    desc: StreamDesc,
    packets: u64,
    keyframes: u64,
    first: Option<f64>,
    /// Tiempo más alto visto (incluida la duración del paquete).
    high: Option<f64>,
    /// Marcas solo de PTS (sin DTS) en vídeo: hay que tolerar el reordenado.
    pts_only: bool,
    in_regression: bool,
    regression_start_packets: u64,
    regressions: Incidents,
    gaps: Incidents,
    corrupt: Incidents,
    durations: Vec<f64>,
}

impl StreamState {
    fn new(desc: StreamDesc) -> Self {
        Self {
            desc,
            packets: 0,
            keyframes: 0,
            first: None,
            high: None,
            pts_only: false,
            in_regression: false,
            regression_start_packets: 0,
            regressions: Incidents::default(),
            gaps: Incidents::default(),
            corrupt: Incidents::default(),
            durations: Vec::new(),
        }
    }

    /// Duración típica de un paquete: mediana de los primeros que se vieron.
    fn typical_duration(&self) -> f64 {
        if self.durations.is_empty() {
            return 0.04;
        }
        let mut sorted = self.durations.clone();
        sorted.sort_by(f64::total_cmp);
        sorted[sorted.len() / 2].clamp(0.001, 1.0)
    }

    fn tolerance(&self) -> f64 {
        // Con solo PTS el vídeo con fotogramas B va adelante y atrás unos fotogramas.
        if self.pts_only {
            (self.typical_duration() * 24.0).max(1.0)
        } else {
            (self.typical_duration() * 3.0).max(0.25)
        }
    }

    fn gap_threshold(&self) -> f64 {
        (self.typical_duration() * 30.0).max(2.0)
    }
}

/// Saltos mayores que esto son el reinicio del reloj de 33 bits de MPEG-TS, no daños.
const TS_WRAP_SECS: f64 = 90_000.0;

pub(crate) struct TimelineAnalyzer {
    streams: Vec<StreamState>,
    /// Contenedores donde los reinicios de reloj son normales (MPEG-TS, PS…).
    lenient_resets: bool,
    pub(crate) last_time: f64,
}

impl TimelineAnalyzer {
    pub(crate) fn new(streams: Vec<StreamDesc>, format_name: &str) -> Self {
        let format = format_name.to_ascii_lowercase();
        Self {
            streams: streams.into_iter().map(StreamState::new).collect(),
            lenient_resets: format.contains("mpegts")
                || format.contains("mpeg")
                || format.contains("vob"),
            last_time: 0.0,
        }
    }

    pub(crate) fn push(&mut self, packet: &Packet) {
        let lenient = self.lenient_resets;
        let Some(state) = self
            .streams
            .iter_mut()
            .find(|s| s.desc.index == packet.stream)
        else {
            return;
        };
        state.packets += 1;
        if packet.key {
            state.keyframes += 1;
        }
        let ts = match (packet.dts, packet.pts) {
            (Some(dts), _) => dts,
            (None, Some(pts)) => {
                if state.desc.kind == StreamKind::Video {
                    state.pts_only = true;
                }
                pts
            }
            (None, None) => {
                if packet.corrupt {
                    let at = state.high.unwrap_or(0.0);
                    state.corrupt.push(at, at, 0.0, 2.0);
                }
                return;
            }
        };
        let dur = packet.duration.filter(|d| *d > 0.0 && *d < 10.0);
        if let Some(d) = dur {
            if state.durations.len() < 256 {
                state.durations.push(d);
            }
        }
        let end = ts + dur.unwrap_or(0.0);
        self.last_time = self.last_time.max(ts);
        if packet.corrupt {
            state.corrupt.push(ts, end, 0.0, 2.0);
        }

        let Some(high) = state.high else {
            state.first = Some(ts);
            state.high = Some(end);
            return;
        };
        let tolerance = state.tolerance();
        if ts < high - tolerance {
            let back = high - ts;
            if back > TS_WRAP_SECS {
                // Reinicio del reloj: se sigue desde aquí.
                state.high = Some(end);
                return;
            }
            if !state.in_regression {
                state.in_regression = true;
                state.regression_start_packets = state.packets;
                state.regressions.push(high, high, back, 0.0);
            } else if let Some(last) = state.regressions.list.last_mut() {
                last.count += 1;
                last.magnitude = last.magnitude.max(back);
            }
            if lenient && back > 1.0 && state.packets - state.regression_start_packets > 50 {
                // En TS un reinicio de reloj es normal: se toma como nuevo origen.
                state.high = Some(end);
                state.in_regression = false;
            }
            return;
        }
        if state.in_regression {
            state.in_regression = false;
        }
        let threshold = state.gap_threshold();
        if ts > high + threshold {
            let gap = ts - high;
            if gap > TS_WRAP_SECS {
                state.high = Some(end);
                return;
            }
            state.gaps.push(high, ts, gap, 0.0);
        }
        if end > high {
            state.high = Some(end);
        }
    }

    /// Convierte lo visto en problemas. `duration` es la duración del contenedor.
    pub(crate) fn finish(self, duration: Option<f64>) -> Vec<Issue> {
        let mut issues = Vec::new();
        let lenient = self.lenient_resets;
        let longest_end = self
            .streams
            .iter()
            .filter_map(|s| s.high)
            .fold(0.0f64, f64::max);
        let reference_end = duration.filter(|d| *d > 0.0).unwrap_or(longest_end);

        for state in &self.streams {
            let label = state.desc.label.clone();
            if state.packets == 0 {
                issues.push(
                    Issue::new(
                        IssueKind::EmptyStream,
                        Verdict::Damaged,
                        tr!(
                            "La pista de {label} no trae datos",
                            "The {label} track has no data"
                        ),
                    )
                    .on(&label),
                );
                continue;
            }
            if state.desc.kind == StreamKind::Video && state.keyframes == 0 && state.packets > 10 {
                issues.push(
                    Issue::new(
                        IssueKind::NoKeyframes,
                        Verdict::Damaged,
                        tr_str!(
                            "El vídeo no tiene ningún fotograma clave",
                            "The video has no keyframes"
                        ),
                    )
                    .on(&label),
                );
            }
            for inc in &state.regressions.list {
                // Retrocesos minúsculos (un fotograma) no se notan; los grandes son trozos repetidos.
                let severity = if inc.magnitude >= 1.0 && !lenient {
                    Verdict::Damaged
                } else {
                    Verdict::Warning
                };
                issues.push(
                    Issue::new(
                        IssueKind::TimestampRegression,
                        severity,
                        tr!(
                            "El {} vuelve {:.1} s atrás: trozo repetido o solapado",
                            "The {} jumps back {:.1} s: repeated or overlapping chunk",
                            label,
                            inc.magnitude
                        ),
                    )
                    .on(&label)
                    .at(inc.start, None)
                    .times(inc.count),
                );
            }
            for inc in &state.gaps.list {
                let severity = if inc.magnitude > 10.0 {
                    Verdict::Damaged
                } else {
                    Verdict::Warning
                };
                issues.push(
                    Issue::new(
                        IssueKind::TimestampGap,
                        severity,
                        tr!(
                            "Al {} le faltan {:.1} s",
                            "The {} is missing {:.1} s",
                            label,
                            inc.magnitude
                        ),
                    )
                    .on(&label)
                    .at(inc.start, Some(inc.end)),
                );
            }
            for inc in &state.corrupt.list {
                issues.push(
                    Issue::new(
                        IssueKind::CorruptPacket,
                        Verdict::Damaged,
                        tr!(
                            "Paquetes corruptos en el {label}",
                            "Corrupt packets in the {label}"
                        ),
                    )
                    .on(&label)
                    .at(inc.start, Some(inc.end))
                    .times(inc.count),
                );
            }
            if let Some(high) = state.high {
                let missing = reference_end - high;
                let allowed = (reference_end * 0.03).max(5.0);
                if reference_end > 30.0 && missing > allowed {
                    issues.push(
                        Issue::new(
                            IssueKind::Truncated,
                            Verdict::Damaged,
                            tr!(
                                "El {label} se corta {:.0} s antes del final",
                                "The {label} cuts off {:.0} s before the end",
                                missing
                            ),
                        )
                        .on(&label)
                        .at(high, Some(reference_end)),
                    );
                }
            }
        }
        issues
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video() -> StreamDesc {
        StreamDesc {
            index: 0,
            kind: StreamKind::Video,
            label: "vídeo".into(),
        }
    }

    fn audio() -> StreamDesc {
        StreamDesc {
            index: 1,
            kind: StreamKind::Audio,
            label: "audio".into(),
        }
    }

    fn pkt(stream: u32, dts: f64, dur: f64) -> Packet {
        Packet {
            stream,
            pts: Some(dts),
            dts: Some(dts),
            duration: Some(dur),
            size: 1000,
            key: false,
            corrupt: false,
        }
    }

    fn run(streams: Vec<StreamDesc>, packets: &[Packet], duration: Option<f64>) -> Vec<Issue> {
        let mut analyzer = TimelineAnalyzer::new(streams, "matroska,webm");
        for p in packets {
            analyzer.push(p);
        }
        analyzer.finish(duration)
    }

    fn clean_video(seconds: f64) -> Vec<Packet> {
        let frames = (seconds * 25.0) as usize;
        (0..frames)
            .map(|i| {
                let mut p = pkt(0, i as f64 * 0.04, 0.04);
                p.key = i % 50 == 0;
                p
            })
            .collect()
    }

    #[test]
    fn parses_compact_ffprobe_lines() {
        let p = parse_packet_line(
            "stream_index=1|pts_time=12.500000|dts_time=N/A|duration_time=0.021333|size=768|flags=KC_",
        )
        .unwrap();
        assert_eq!(p.stream, 1);
        assert_eq!(p.pts, Some(12.5));
        assert_eq!(p.dts, None);
        assert!(p.key && p.corrupt);
        assert_eq!(p.size, 768);
        assert!(parse_packet_line("garbage").is_none());
    }

    #[test]
    fn clean_stream_has_no_issues() {
        assert!(run(vec![video()], &clean_video(120.0), Some(120.0)).is_empty());
    }

    #[test]
    fn repeated_chunk_is_reported_once_as_damage() {
        // 0-60 s, luego vuelven a aparecer 30-40 s, y sigue en 60 s.
        let mut packets = clean_video(60.0);
        packets.extend(clean_video(40.0).into_iter().skip(30 * 25));
        packets.extend(clean_video(120.0).into_iter().skip(60 * 25));
        let issues = run(vec![video()], &packets, Some(120.0));
        let regressions: Vec<_> = issues
            .iter()
            .filter(|i| i.kind == IssueKind::TimestampRegression)
            .collect();
        assert_eq!(regressions.len(), 1, "{issues:?}");
        assert_eq!(regressions[0].severity, Verdict::Damaged);
        assert!((regressions[0].at_secs.unwrap() - 60.0).abs() < 0.1);
        assert!(regressions[0].count > 200);
    }

    #[test]
    fn b_frame_reordering_with_only_pts_is_not_damage() {
        // Orden de decodificación I P B B: los PTS van y vienen un par de fotogramas.
        let order = [0.0, 0.12, 0.04, 0.08];
        let mut packets = Vec::new();
        for gop in 0..500 {
            for (i, off) in order.iter().enumerate() {
                packets.push(Packet {
                    stream: 0,
                    pts: Some(gop as f64 * 0.16 + off),
                    dts: None,
                    duration: Some(0.04),
                    size: 10,
                    key: i == 0,
                    corrupt: false,
                });
            }
        }
        assert!(run(vec![video()], &packets, Some(80.0)).is_empty());
    }

    #[test]
    fn gaps_and_truncation_are_found() {
        let mut packets: Vec<Packet> = clean_video(30.0);
        packets.extend(clean_video(100.0).into_iter().skip(45 * 25));
        let issues = run(vec![video()], &packets, Some(200.0));
        assert!(issues
            .iter()
            .any(|i| i.kind == IssueKind::TimestampGap && i.severity == Verdict::Damaged));
        assert!(issues.iter().any(|i| i.kind == IssueKind::Truncated));
    }

    #[test]
    fn corrupt_flags_and_empty_streams_are_damage() {
        let mut packets = clean_video(20.0);
        packets[100].corrupt = true;
        packets[101].corrupt = true;
        let issues = run(vec![video(), audio()], &packets, Some(20.0));
        let corrupt: Vec<_> = issues
            .iter()
            .filter(|i| i.kind == IssueKind::CorruptPacket)
            .collect();
        assert_eq!(corrupt.len(), 1);
        assert_eq!(corrupt[0].count, 2);
        assert!(issues.iter().any(|i| i.kind == IssueKind::EmptyStream));
    }

    #[test]
    fn mpegts_clock_reset_is_tolerated() {
        let mut analyzer = TimelineAnalyzer::new(vec![audio()], "mpegts");
        for i in 0..2000 {
            analyzer.push(&pkt(1, 500.0 + i as f64 * 0.032, 0.032));
        }
        for i in 0..2000 {
            analyzer.push(&pkt(1, i as f64 * 0.032, 0.032));
        }
        let issues = analyzer.finish(None);
        assert!(
            issues.iter().all(|i| i.severity < Verdict::Damaged),
            "{issues:?}"
        );
    }
}
