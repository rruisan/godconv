//! Un vídeo o audio → subtítulos `.srt`: ffmpeg extrae el audio y whisper-cli lo transcribe.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tauri::AppHandle;
use tauri_plugin_shell::process::{CommandChild, CommandEvent};
use tauri_plugin_shell::ShellExt;

use super::layout::Layout;
use crate::infra::ffmpeg::run_ffmpeg_watch;

/// La GPU (y su VRAM) es de una transcripción cada vez.
static RUN_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub struct Transcript {
    pub srt: String,
    /// Idioma detectado por Whisper (`es`, `en`…), si lo ha dicho.
    pub language: Option<String>,
}

/// `language`: código de dos letras o `auto`. `quality`: `fast`, `balanced` o `precise`.
/// `None` = no se oyó voz.
/// El proceso se registra en `child_slot` para que pausar/borrar pueda matarlo.
pub async fn transcribe_to_srt(
    app: &AppHandle,
    media: &Path,
    language: &str,
    quality: &str,
    cancelled: &AtomicBool,
    child_slot: &Arc<Mutex<Option<CommandChild>>>,
    mut on_progress: impl FnMut(f32),
) -> Result<Option<Transcript>, String> {
    let layout = Layout::of(app);
    if !layout.is_installed() {
        return Err("El motor de voz no está instalado.".into());
    }
    let _gpu = RUN_LOCK.lock().await;
    // Con el candado nadie más usa la carpeta: lo que haya es resto de un cierre brusco.
    if let Ok(entries) = std::fs::read_dir(layout.tmp()) {
        for entry in entries.flatten() {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    let tmp = layout.tmp().join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&tmp)
        .map_err(|e| format!("No se pudo crear la carpeta temporal: {e}"))?;
    let result = run_in(
        app,
        &layout,
        &tmp,
        media,
        language,
        quality,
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
    language: &str,
    quality: &str,
    cancelled: &AtomicBool,
    child_slot: &Arc<Mutex<Option<CommandChild>>>,
    on_progress: &mut impl FnMut(f32),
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
        .map_err(|e| format!("No se pudo extraer el audio: {e}"))?;
    if cancelled.load(Ordering::SeqCst) {
        return Err("Cancelado".into());
    }

    let out_base = tmp.join("out");
    let decode = decode_for(quality);
    let args = [
        "-m",
        &layout.model().to_string_lossy(),
        "-f",
        &wav.to_string_lossy(),
        "-l",
        language,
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
    crate::infra::log::process_start("whisper-cli", &args);
    let (mut rx, child) = app
        .shell()
        .command(layout.exe())
        .current_dir(layout.engine_dir())
        .args(args)
        .spawn()
        .map_err(|e| format!("No se pudo ejecutar whisper-cli: {e}"))?;
    if let Ok(mut slot) = child_slot.lock() {
        *slot = Some(child);
    }

    let mut detected = None;
    let mut tail = String::new();
    let mut exit = None;
    while let Some(event) = rx.recv().await {
        if cancelled.load(Ordering::SeqCst) {
            break;
        }
        match event {
            CommandEvent::Stdout(bytes) | CommandEvent::Stderr(bytes) => {
                let chunk = String::from_utf8_lossy(&bytes);
                for line in chunk.lines() {
                    crate::infra::log::process_line("whisper-cli", line);
                    if let Some(percent) = parse_progress(line) {
                        on_progress(percent / 100.0);
                    } else if let Some(lang) = parse_detected_language(line) {
                        detected = Some(lang);
                    } else if !line.trim().is_empty() {
                        tail.push_str(line.trim());
                        tail.push('\n');
                        if tail.len() > 8_000 {
                            let cut = tail.len() - 4_000;
                            let cut = (cut..tail.len())
                                .find(|i| tail.is_char_boundary(*i))
                                .unwrap_or(0);
                            tail.drain(..cut);
                        }
                    }
                }
            }
            CommandEvent::Terminated(payload) => {
                exit = payload.code;
                crate::infra::log::process_end("whisper-cli", exit);
                break;
            }
            CommandEvent::Error(err) => {
                crate::infra::log::process_end("whisper-cli", None);
                return Err(err);
            }
            _ => {}
        }
    }
    if let Ok(mut slot) = child_slot.lock() {
        slot.take();
    }
    if cancelled.load(Ordering::SeqCst) {
        if exit.is_none() {
            crate::infra::log::process_end("whisper-cli", None);
        }
        return Err("Cancelado".into());
    }
    if exit != Some(0) {
        return Err(whisper_error(&tail));
    }

    let srt = std::fs::read_to_string(out_base.with_extension("srt")).unwrap_or_default();
    if !srt.contains("-->") {
        return Ok(None);
    }
    on_progress(1.0);
    Ok(Some(Transcript {
        srt,
        language: detected,
    }))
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

fn whisper_error(tail: &str) -> String {
    let line = tail
        .lines()
        .rev()
        .find(|l| {
            let lower = l.to_ascii_lowercase();
            lower.contains("error") || lower.contains("failed") || lower.contains("cuda")
        })
        .or_else(|| tail.lines().last())
        .unwrap_or("whisper-cli terminó sin dar detalles");
    format!("Fallo al transcribir: {line}")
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
