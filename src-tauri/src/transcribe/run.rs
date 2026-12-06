//! Un vídeo o audio → subtítulos: ffmpeg extrae el audio, whisper-cli lo transcribe y, si se
//! pide, sherpa-onnx separa las voces.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tauri::AppHandle;
use tauri_plugin_shell::process::CommandChild;

use super::diarize::diarize;
use super::layout::Layout;
use super::process::{run_tool, useful_error, Tool};
use super::speakers::{mark_speakers, Speakers};
use super::words::{parse_segments, whisper_text};
use crate::formats::subtitles::{parse_text, Cue};
use crate::infra::ffmpeg::run_ffmpeg_watch;

/// La GPU (y su VRAM) es de una transcripción cada vez.
static RUN_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Parte del progreso de un archivo que se lleva Whisper cuando también se separan voces. En
/// GPU los dos pasos tardan del mismo orden; el tiempo restante se corrige solo al avanzar.
const SPEECH_SHARE: f32 = 0.6;

pub struct Request<'a> {
    /// Código de dos letras o `auto`.
    pub language: &'a str,
    /// `fast`, `balanced` o `precise`.
    pub quality: &'a str,
    /// Separar y marcar las voces. Requiere [`super::ensure_speakers_installed`].
    pub speakers: Option<Speakers>,
}

/// En qué paso va la transcripción de un archivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Speech,
    Speakers,
}

pub struct Transcript {
    pub cues: Vec<Cue>,
    /// Idioma detectado por Whisper (`es`, `en`…), si lo ha dicho.
    pub language: Option<String>,
    /// Algo que no salió pero no impide usar los subtítulos (p. ej. no se separaron las voces).
    pub note: Option<String>,
}

/// `None` = no se oyó voz. `on_progress(paso, fracción 0..1 del archivo entero)`.
/// El proceso en marcha se registra en `child_slot` para que pausar/borrar pueda matarlo.
pub async fn transcribe(
    app: &AppHandle,
    media: &Path,
    request: &Request<'_>,
    cancelled: &AtomicBool,
    child_slot: &Arc<Mutex<Option<CommandChild>>>,
    mut on_progress: impl FnMut(Phase, f32),
) -> Result<Option<Transcript>, String> {
    let layout = Layout::of(app);
    if !layout.is_installed() {
        return Err(tr_str!(
            "El motor de voz no está instalado.",
            "The speech engine is not installed."
        )
        .into());
    }
    let _gpu = RUN_LOCK.lock().await;
    // Con el candado nadie más usa la carpeta: lo que haya es resto de un cierre brusco.
    if let Ok(entries) = std::fs::read_dir(layout.tmp()) {
        for entry in entries.flatten() {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    let tmp = layout.tmp().join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&tmp).map_err(|e| {
        tr!(
            "No se pudo crear la carpeta temporal: {e}",
            "Could not create the temporary folder: {e}"
        )
    })?;
    let result = run_in(
        app,
        &layout,
        &tmp,
        media,
        request,
        cancelled,
        child_slot,
        &mut on_progress,
    )
    .await;
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

#[allow(clippy::too_many_arguments)]
async fn run_in(
    app: &AppHandle,
    layout: &Layout,
    tmp: &Path,
    media: &Path,
    request: &Request<'_>,
    cancelled: &AtomicBool,
    child_slot: &Arc<Mutex<Option<CommandChild>>>,
    on_progress: &mut impl FnMut(Phase, f32),
) -> Result<Option<Transcript>, String> {
    let wav = tmp.join("audio.wav");
    let ffmpeg_args = [
        "-y",
        "-i",
        &media.to_string_lossy(),
        "-map",
        "0:a:0",
        "-vn",
        "-ac",
        "1",
        "-ar",
        "16000",
        "-c:a",
        "pcm_s16le",
        &wav.to_string_lossy(),
    ]
    .map(String::from)
    .to_vec();
    run_ffmpeg_watch(app, ffmpeg_args, cancelled, |_| {})
        .await
        .map_err(|e| {
            tr!(
                "No se pudo extraer el audio: {e}",
                "Could not extract the audio: {e}"
            )
        })?;
    if cancelled.load(Ordering::SeqCst) {
        return Err("Cancelado".into());
    }

    let speech_share = if request.speakers.is_some() {
        SPEECH_SHARE
    } else {
        1.0
    };
    let out_base = tmp.join("out");
    let detected = run_whisper(
        app,
        layout,
        &wav,
        &out_base,
        request,
        cancelled,
        child_slot,
        &mut |fraction| on_progress(Phase::Speech, fraction * speech_share),
    )
    .await?;

    let raw = std::fs::read(out_base.with_extension("srt")).map_err(|e| {
        tr!(
            "Whisper no dejó los subtítulos: {e}",
            "Whisper didn't produce the subtitles: {e}"
        )
    })?;
    let srt = whisper_text(&raw);
    if !srt.contains("-->") {
        return Ok(None);
    }
    let mut cues = parse_text(&srt, "srt")?;
    let language =
        detected.or_else(|| (request.language != "auto").then(|| request.language.into()));

    let mut note = None;
    let mut last_phase = Phase::Speech;
    if let Some(speakers) = request.speakers {
        last_phase = Phase::Speakers;
        let marked = separate_speakers(
            app,
            layout,
            &wav,
            &out_base.with_extension("json"),
            speakers,
            request.quality,
            language.as_deref().unwrap_or(""),
            cancelled,
            child_slot,
            &mut |fraction| {
                on_progress(
                    Phase::Speakers,
                    speech_share + fraction * (1.0 - speech_share),
                )
            },
        )
        .await;
        match marked {
            Ok(Some(marked)) => cues = marked,
            Ok(None) => {}
            Err(_) if cancelled.load(Ordering::SeqCst) => return Err("Cancelado".into()),
            Err(err) => {
                tracing::warn!(error = %err, "subtítulos sin separar hablantes");
                note = Some(err);
            }
        }
    }
    on_progress(last_phase, 1.0);
    Ok(Some(Transcript {
        cues,
        language,
        note,
    }))
}

/// Deja `out_base.srt` (y `out_base.json` con tiempos por token si se separan voces).
/// Devuelve el idioma detectado, si Whisper lo dijo.
#[allow(clippy::too_many_arguments)]
async fn run_whisper(
    app: &AppHandle,
    layout: &Layout,
    wav: &Path,
    out_base: &Path,
    request: &Request<'_>,
    cancelled: &AtomicBool,
    child_slot: &Arc<Mutex<Option<CommandChild>>>,
    on_progress: &mut impl FnMut(f32),
) -> Result<Option<String>, String> {
    let decode = decode_for(request.quality);
    let mut args = [
        "-m",
        &layout.model().to_string_lossy(),
        "-f",
        &wav.to_string_lossy(),
        "-l",
        request.language,
        "-bs",
        decode.beam,
        "-bo",
        decode.best_of,
        "-osrt",
        "-of",
        &out_base.to_string_lossy(),
        "-pp",
        "--vad",
        "--vad-model",
        &layout.vad().to_string_lossy(),
    ]
    .map(String::from)
    .to_vec();
    if request.speakers.is_some() {
        // Mismo resultado, más los tiempos de cada token para partir frases por voz.
        args.push("-ojf".into());
    }

    let mut detected = None;
    let exit = run_tool(
        app,
        Tool {
            name: "whisper-cli",
            exe: &layout.exe(),
            cwd: &layout.engine_dir(),
            args,
            low_priority: false,
        },
        cancelled,
        child_slot,
        |_, line| {
            if let Some(percent) = parse_progress(line) {
                on_progress(percent / 100.0);
                true
            } else if let Some(lang) = parse_detected_language(line) {
                detected = Some(lang);
                true
            } else {
                false
            }
        },
    )
    .await?;
    if exit.code != Some(0) {
        let line = useful_error(
            &exit.tail,
            &["error", "failed", "cuda"],
            tr_str!(
                "whisper-cli terminó sin dar detalles",
                "whisper-cli exited without details"
            ),
        );
        return Err(tr!(
            "Fallo al transcribir: {line}",
            "Transcription failed: {line}"
        ));
    }
    Ok(detected)
}

/// `Ok(None)`: solo se oye una voz y no hay nada que marcar.
#[allow(clippy::too_many_arguments)]
async fn separate_speakers(
    app: &AppHandle,
    layout: &Layout,
    wav: &Path,
    json: &Path,
    speakers: Speakers,
    quality: &str,
    language: &str,
    cancelled: &AtomicBool,
    child_slot: &Arc<Mutex<Option<CommandChild>>>,
    on_progress: &mut impl FnMut(f32),
) -> Result<Option<Vec<Cue>>, String> {
    if !layout.has_diarizer() {
        return Err(tr_str!(
            "El separador de hablantes no está instalado.",
            "The speaker separator is not installed."
        )
        .into());
    }
    let raw = std::fs::read(json).map_err(|e| {
        tr!(
            "Whisper no dejó los tiempos por palabra: {e}",
            "Whisper didn't produce the word timings: {e}"
        )
    })?;
    let segments = parse_segments(&raw)?;
    let turns = diarize(
        app,
        layout,
        wav,
        speakers.count,
        quality,
        cancelled,
        child_slot,
        on_progress,
    )
    .await?;
    Ok(mark_speakers(&segments, &turns, speakers, language))
}

struct Decode {
    /// Candidatos que Whisper compara a la vez. 1 es greedy: una sola lectura.
    beam: &'static str,
    /// Reintentos cuando la primera lectura no convence. Con beam > 1 no se usa.
    best_of: &'static str,
}

/// `fast` es varias veces más rápida; `precise` es la que había fija (beam 5).
fn decode_for(quality: &str) -> Decode {
    match quality {
        "fast" => Decode {
            beam: "1",
            best_of: "1",
        },
        "balanced" => Decode {
            beam: "2",
            best_of: "1",
        },
        _ => Decode {
            beam: "5",
            best_of: "5",
        },
    }
}

/// `whisper_print_progress_callback: progress =  42%`
fn parse_progress(line: &str) -> Option<f32> {
    let rest = line.split("progress =").nth(1)?;
    rest.trim().trim_end_matches('%').trim().parse().ok()
}

/// `whisper_full_with_state: auto-detected language: es (p = 0.98)`
fn parse_detected_language(line: &str) -> Option<String> {
    let rest = line.split("auto-detected language:").nth(1)?;
    let code = rest.split_whitespace().next()?;
    (code.len() >= 2 && code.chars().all(|c| c.is_ascii_alphabetic()))
        .then(|| code.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::{decode_for, parse_detected_language, parse_progress};

    #[test]
    fn quality_picks_how_hard_whisper_searches() {
        let fast = decode_for("fast");
        assert_eq!((fast.beam, fast.best_of), ("1", "1"));
        let balanced = decode_for("balanced");
        assert_eq!((balanced.beam, balanced.best_of), ("2", "1"));
        let precise = decode_for("precise");
        assert_eq!((precise.beam, precise.best_of), ("5", "5"));
        let unknown = decode_for("no-es-una-calidad");
        assert_eq!((unknown.beam, unknown.best_of), ("5", "5"));
    }

    #[test]
    fn reads_whisper_log_lines() {
        assert_eq!(
            parse_progress("whisper_print_progress_callback: progress =  42%"),
            Some(42.0)
        );
        assert_eq!(parse_progress("whisper_init_state: kv self size"), None);
        assert_eq!(
            parse_detected_language(
                "whisper_full_with_state: auto-detected language: es (p = 0.98)"
            )
            .as_deref(),
            Some("es")
        );
        assert_eq!(
            parse_detected_language("[00:00:00.000 --> 00:00:02.000]  hola"),
            None
        );
    }
}
