//! Quién habla cuándo: sherpa-onnx sobre el mismo `.wav` de 16 kHz que transcribe Whisper.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use tauri::AppHandle;
use tauri_plugin_shell::process::CommandChild;

use super::layout::Layout;
use super::process::{run_tool, useful_error, Stream, Tool};

/// Un tramo de voz de una persona. `speaker` es el número que le da sherpa-onnx (desde 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Turn {
    pub start_ms: i64,
    pub end_ms: i64,
    pub speaker: u32,
}

/// Distancia (1 − coseno) bajo la que dos grupos de voz se dan por la misma persona cuando no
/// se sabe cuántas hay. sherpa-onnx agrupa por enlace completo (todas las parejas deben estar
/// cerca), así que con su 0.5 de serie una misma voz en un vídeo largo acaba partida en varias.
/// Con valores más altos el riesgo es juntar a dos personas, y ese riesgo crece despacio, porque
/// para juntarlas todas las parejas entre ellas tendrían que quedar por debajo.
const AUTO_THRESHOLD: f32 = 0.8;

/// Turnos ordenados por inicio. `count`: cuántas personas hay, si se sabe.
#[allow(clippy::too_many_arguments)]
pub(super) async fn diarize(
    app: &AppHandle,
    layout: &Layout,
    wav: &Path,
    count: Option<u32>,
    quality: &str,
    cancelled: &AtomicBool,
    child_slot: &Arc<Mutex<Option<CommandChild>>>,
    mut on_progress: impl FnMut(f32),
) -> Result<Vec<Turn>, String> {
    let args = args_for(layout, wav, count, quality, threads());
    let mut turns = Vec::new();
    let exit = run_tool(
        app,
        Tool {
            name: "sherpa-onnx",
            exe: &layout.diarizer_exe(),
            cwd: &layout.root,
            args,
            low_priority: true,
        },
        cancelled,
        child_slot,
        |stream, line| {
            if stream == Stream::Out {
                if let Some(turn) = parse_turn(line) {
                    turns.push(turn);
                    return true;
                }
            } else if let Some(percent) = parse_progress(line) {
                on_progress(percent / 100.0);
                return true;
            }
            false
        },
    )
    .await?;
    if exit.code != Some(0) {
        let line = useful_error(
            &exit.tail,
            &["error", "failed", "expect", "invalid", "please"],
            tr_str!(
                "sherpa-onnx terminó sin dar detalles",
                "sherpa-onnx exited without details"
            ),
        );
        return Err(tr!(
            "Fallo al separar hablantes: {line}",
            "Speaker separation failed: {line}"
        ));
    }
    turns.sort_by_key(|t| (t.start_ms, t.end_ms));
    Ok(turns)
}

/// Las rutas van relativas a `layout.root` (que es la carpeta de trabajo): ver
/// [`Layout::relative`].
fn args_for(
    layout: &Layout,
    wav: &Path,
    count: Option<u32>,
    quality: &str,
    threads: usize,
) -> Vec<String> {
    let rel = |path: &Path| layout.relative(path).to_string_lossy().into_owned();
    let clustering = match count {
        Some(n) => format!("--clustering.num-clusters={n}"),
        None => format!("--clustering.cluster-threshold={AUTO_THRESHOLD}"),
    };
    vec![
        format!(
            "--segmentation.pyannote-model={}",
            rel(&layout.segmentation())
        ),
        format!(
            "--segmentation.pyannote-window-shift-ratio={}",
            window_shift_for(quality)
        ),
        format!("--segmentation.num-threads={threads}"),
        format!("--embedding.model={}", rel(&layout.embedding())),
        format!("--embedding.num-threads={threads}"),
        clustering,
        rel(wav),
    ]
}

/// Cuánto avanza la ventana de 10 s de pyannote, en fracción de ventana. Cada paso calcula
/// una huella por voz, así que es lo que más pesa: 0.1 (la de serie) es la más fina y lenta.
fn window_shift_for(quality: &str) -> &'static str {
    match quality {
        "fast" => "0.5",
        "balanced" => "0.25",
        _ => "0.1",
    }
}

/// Va en CPU, después de Whisper y nunca a la vez: un hilo por núcleo físico (la prioridad baja
/// deja sitio al resto del equipo).
fn threads() -> usize {
    let logical = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    (logical / 2).max(1)
}

/// `12.345 -- 15.678 speaker_01` (con `confidence=…` detrás si se pidiera).
fn parse_turn(line: &str) -> Option<Turn> {
    let mut parts = line.split_whitespace();
    let start: f64 = parts.next()?.parse().ok()?;
    if parts.next()? != "--" {
        return None;
    }
    let end: f64 = parts.next()?.parse().ok()?;
    let speaker = parts.next()?.strip_prefix("speaker_")?.parse().ok()?;
    let to_ms = |s: f64| (s * 1000.0).round() as i64;
    (start.is_finite() && end.is_finite() && end > start && start >= 0.0).then(|| Turn {
        start_ms: to_ms(start),
        end_ms: to_ms(end),
        speaker,
    })
}

/// `progress 42.00%`
fn parse_progress(line: &str) -> Option<f32> {
    let rest = line.trim().strip_prefix("progress")?;
    rest.trim().trim_end_matches('%').trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{args_for, parse_progress, parse_turn, Layout, Turn};

    #[test]
    fn reads_turn_lines() {
        assert_eq!(
            parse_turn("0.318 -- 6.865 speaker_00"),
            Some(Turn {
                start_ms: 318,
                end_ms: 6865,
                speaker: 0
            })
        );
        assert_eq!(
            parse_turn("12.000 -- 13.500 speaker_11 confidence=0.731"),
            Some(Turn {
                start_ms: 12_000,
                end_ms: 13_500,
                speaker: 11
            })
        );
        for line in [
            "Started",
            "OfflineSpeakerDiarizationConfig(segmentation=...)",
            "1.0 -- 0.5 speaker_00",
            "1.0 - 2.0 speaker_00",
            "1.0 -- 2.0 hablante_00",
            "",
        ] {
            assert_eq!(parse_turn(line), None, "{line}");
        }
    }

    #[test]
    fn reads_progress_lines() {
        assert_eq!(parse_progress("progress 42.50%"), Some(42.5));
        assert_eq!(parse_progress("Duration : 3.000 s"), None);
    }

    #[test]
    fn builds_relative_ascii_arguments() {
        let layout = Layout {
            root: PathBuf::from(r"C:\Users\Iñaki\AppData\Local\godconv\whisper"),
        };
        let wav = layout.tmp().join("job").join("audio.wav");
        let auto = args_for(&layout, &wav, None, "fast", 4);
        assert_eq!(
            auto,
            [
                r"--segmentation.pyannote-model=speakers\models\pyannote-segmentation-3-0.onnx",
                "--segmentation.pyannote-window-shift-ratio=0.5",
                "--segmentation.num-threads=4",
                r"--embedding.model=speakers\models\wespeaker_en_voxceleb_resnet34_LM.onnx",
                "--embedding.num-threads=4",
                "--clustering.cluster-threshold=0.8",
                r"tmp\job\audio.wav",
            ]
        );
        let known = args_for(&layout, &wav, Some(3), "precise", 4);
        assert!(known.contains(&"--clustering.num-clusters=3".to_string()));
        assert!(known.contains(&"--segmentation.pyannote-window-shift-ratio=0.1".to_string()));
    }

    /// Cruza salidas reales: por cada `<nombre>.json` de whisper-cli (`-ojf`) y cada
    /// `<nombre>.<modo>.turns.txt` de sherpa-onnx de la carpeta, escribe
    /// `<nombre>.<modo>.{label,dash}.srt` al lado.
    /// `GODCONV_SPEAKERS_OUT=<carpeta> cargo test marks_real_outputs -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn marks_real_outputs() {
        use super::super::speakers::{mark_speakers, Marks, Speakers};
        use super::super::words::parse_segments;
        use crate::formats::subtitles::write_format;

        let dir =
            PathBuf::from(std::env::var("GODCONV_SPEAKERS_OUT").expect("GODCONV_SPEAKERS_OUT"));
        let mut done = 0;
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some((base, mode)) = name
                .strip_suffix(".turns.txt")
                .and_then(|stem| stem.rsplit_once('.'))
            else {
                continue;
            };
            let Ok(json) = std::fs::read(dir.join(format!("{base}.json"))) else {
                continue;
            };
            let segments = parse_segments(&json).unwrap();
            let turns: Vec<Turn> = std::fs::read_to_string(entry.path())
                .unwrap()
                .lines()
                .filter_map(parse_turn)
                .collect();
            let count = mode.strip_prefix('n').and_then(|n| n.parse().ok());
            for (marks, tag) in [(Marks::Label, "label"), (Marks::Dash, "dash")] {
                let cues = mark_speakers(&segments, &turns, Speakers { marks, count }, "en");
                let out = dir.join(format!("{base}.{mode}.{tag}.srt"));
                match cues {
                    Some(cues) => {
                        std::fs::write(&out, write_format(&cues, "srt").unwrap()).unwrap()
                    }
                    None => println!("{base}.{mode}: una sola voz, sin marcas"),
                }
            }
            println!(
                "{base}.{mode}: {} frases, {} turnos",
                segments.len(),
                turns.len()
            );
            done += 1;
        }
        assert!(
            done > 0,
            "no hay pares .json + .turns.txt en {}",
            dir.display()
        );
    }
}
