use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tauri::AppHandle;
use tauri_plugin_shell::process::CommandChild;

use crate::convert::ffmpeg_run::run_ffmpeg_progress;
use crate::convert::output::{finalize, tmp_path};
use crate::convert::progress::{emit_job_progress, JobEmitter};
use crate::formats::subtitles;
use crate::infra::ffmpeg::kill_child;
use crate::ocr;
use crate::probe::{ext_of, ProbeResult};

pub(super) async fn convert_subs(
    app: &AppHandle,
    id: &str,
    input: &str,
    output: &Path,
    format: &str,
    probe: &ProbeResult,
    cancelled: Arc<AtomicBool>,
    child: Arc<Mutex<Option<CommandChild>>>,
) -> Result<(), String> {
    let ext = ext_of(Path::new(input));
    let is_container = matches!(
        ext.as_str(),
        "mkv" | "mp4" | "webm" | "avi" | "mov" | "m4v" | "ts" | "m2ts" | "wmv"
    );

    if probe.has_bitmap_subs && !probe.has_text_subs {
        let stage = tr_str!("Leyendo subtítulos de imagen…", "Reading image subtitles…");
        emit_job_progress(app, id, 2.0, 0, 0, Some(stage));
        let sup_bytes = if is_container || probe.kind == "video" {
            extract_bitmap_sup(app, id, input, probe, cancelled.clone(), child).await?
        } else {
            std::fs::read(input)
                .map_err(|e| tr!("No se pudo leer el SUP: {e}", "Couldn't read the SUP: {e}"))?
        };
        if cancelled.load(Ordering::SeqCst) {
            return Err("Cancelado".into());
        }
        let stage = tr_str!("Decodificando PGS…", "Decoding PGS…");
        emit_job_progress(app, id, 3.0, 0, 0, Some(stage));
        let duration_ms = probe.duration_ms;
        let text_lang = ocr::packs::bitmap_sub_language(app, input).await;
        let language = ocr::resolve_language(text_lang.as_deref(), &ocr::installed_languages());
        let Some(engine_tag) = language.engine_tag().map(ToOwned::to_owned) else {
            return Err(match &language {
                ocr::OcrLanguage::Missing { wanted } if ocr::packs::is_installable(wanted) => {
                    tr!(
                        "Falta el paquete OCR de este idioma; conviértelo de nuevo e instálalo cuando la app lo pida.",
                        "The OCR pack for this language is missing; convert it again and install it when the app asks."
                    )
                }
                _ => tr!(
                    "Windows no tiene OCR para el idioma de estos subtítulos.",
                    "Windows has no OCR for the language of these subtitles."
                ),
            });
        };
        let emitter = JobEmitter::new(app, id, duration_ms);
        let cancelled_ocr = cancelled.clone();
        let cues = tauri::async_runtime::spawn_blocking(move || {
            ocr::ocr_sup_to_cues(
                &sup_bytes,
                duration_ms,
                &cancelled_ocr,
                &engine_tag,
                text_lang.as_deref(),
                &|percent, encoded_ms, stage, force| {
                    emitter.emit(percent, encoded_ms, stage, force)
                },
            )
        })
        .await
        .map_err(|e| tr!("El OCR se interrumpió: {e}", "OCR was interrupted: {e}"))??;
        let body = subtitles::write_format(&cues, format)?;
        let tmp = tmp_path(output);
        std::fs::write(&tmp, body).map_err(|e| {
            tr!(
                "No se pudo escribir el temporal: {e}",
                "Couldn't write the temporary file: {e}"
            )
        })?;
        return finalize(tmp, output);
    }

    let source_text = if is_container || (probe.kind == "video" && probe.has_text_subs) {
        extract_subs_to_bytes(app, id, input, probe, cancelled.clone(), child).await?
    } else {
        std::fs::read(input).map_err(|e| {
            tr!(
                "No se pudo leer el subtítulo: {e}",
                "Couldn't read the subtitle: {e}"
            )
        })?
    };

    if cancelled.load(Ordering::SeqCst) {
        return Err("Cancelado".into());
    }

    let sniff_ext = if source_text.starts_with(b"[Script Info]")
        || source_text.windows(12).any(|w| w == b"[Events]")
    {
        "ass".to_string()
    } else {
        ext
    };

    let cues = subtitles::parse_bytes(&source_text, &sniff_ext)?;
    if cues.is_empty() {
        return Err(tr!(
            "No se encontraron cues de subtítulo en el archivo.",
            "No subtitle cues found in the file."
        ));
    }
    let body = subtitles::write_format(&cues, format)?;
    let tmp = tmp_path(output);
    std::fs::write(&tmp, body).map_err(|e| {
        tr!(
            "No se pudo escribir el temporal: {e}",
            "Couldn't write the temporary file: {e}"
        )
    })?;
    finalize(tmp, output)
}

async fn extract_bitmap_sup(
    app: &AppHandle,
    id: &str,
    input: &str,
    probe: &ProbeResult,
    cancelled: Arc<AtomicBool>,
    child: Arc<Mutex<Option<CommandChild>>>,
) -> Result<Vec<u8>, String> {
    let tmp = std::env::temp_dir().join(format!("godconv-{id}.sup"));
    let args = vec![
        "-y".into(),
        "-i".into(),
        input.to_string(),
        "-map".into(),
        "0:s:0".into(),
        "-c:s".into(),
        "copy".into(),
        tmp.to_string_lossy().into_owned(),
    ];
    run_ffmpeg_progress(app, args, probe.duration_ms, id, cancelled, child).await?;
    let bytes = std::fs::read(&tmp).map_err(|e| {
        tr!(
            "No se pudo extraer el PGS: {e}",
            "Couldn't extract the PGS: {e}"
        )
    })?;
    let _ = std::fs::remove_file(&tmp);
    Ok(bytes)
}

async fn extract_subs_to_bytes(
    app: &AppHandle,
    id: &str,
    input: &str,
    probe: &ProbeResult,
    cancelled: Arc<AtomicBool>,
    child: Arc<Mutex<Option<CommandChild>>>,
) -> Result<Vec<u8>, String> {
    let tmp_dir = std::env::temp_dir();
    let tmp = tmp_dir.join(format!("godconv-{id}.srt"));
    let args = vec![
        "-y".into(),
        "-i".into(),
        input.to_string(),
        "-map".into(),
        "0:s:0".into(),
        "-c:s".into(),
        "srt".into(),
        tmp.to_string_lossy().into_owned(),
    ];
    match run_ffmpeg_progress(
        app,
        args,
        probe.duration_ms,
        id,
        cancelled.clone(),
        child.clone(),
    )
    .await
    {
        Ok(()) => {
            let bytes = std::fs::read(&tmp).map_err(|e| {
                tr!(
                    "No se pudo leer el subtítulo extraído: {e}",
                    "Couldn't read the extracted subtitle: {e}"
                )
            })?;
            let _ = std::fs::remove_file(&tmp);
            Ok(bytes)
        }
        Err(err) => {
            kill_child(&child);
            let tmp_ass = tmp_dir.join(format!("godconv-{id}.ass"));
            let args = vec![
                "-y".into(),
                "-i".into(),
                input.to_string(),
                "-map".into(),
                "0:s:0".into(),
                "-c:s".into(),
                "ass".into(),
                tmp_ass.to_string_lossy().into_owned(),
            ];
            run_ffmpeg_progress(app, args, probe.duration_ms, id, cancelled, child)
                .await
                .map_err(|_| err)?;
            let bytes = std::fs::read(&tmp_ass).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(&tmp_ass);
            Ok(bytes)
        }
    }
}
