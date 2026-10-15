use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter};
use tauri_plugin_shell::process::CommandChild;

use crate::audio;
use crate::ffmpeg::{kill_child, run_ffmpeg_progress, unique_output};
use crate::probe::{ext_of, probe_path};
use crate::subs;
use crate::types::{JobDone, JobProgress, JobStarted, ProbeResult, StartJobsRequest};

pub struct JobControl {
    pub cancelled: Arc<AtomicBool>,
    pub child: Arc<Mutex<Option<CommandChild>>>,
}

pub fn output_path_for(
    input: &str,
    output_dir: &str,
    mode: &str,
    format: &str,
) -> Result<std::path::PathBuf, String> {
    let input_path = Path::new(input);
    let stem = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("salida");
    let ext = if mode == "audio" {
        audio::output_ext(format)?
    } else {
        subs::output_ext(format)?
    };
    Ok(unique_output(Path::new(output_dir), stem, ext, input_path))
}

pub fn validate_request(req: &StartJobsRequest) -> Result<(), String> {
    if req.files.is_empty() {
        return Err("No hay archivos para convertir.".into());
    }
    if req.output_dir.trim().is_empty() {
        return Err("Elige una carpeta de salida.".into());
    }
    if req.mode != "audio" && req.mode != "subtitles" {
        return Err("Modo no válido.".into());
    }
    Ok(())
}

pub async fn run_job(
    app: AppHandle,
    id: String,
    input: String,
    output: std::path::PathBuf,
    mode: String,
    format: String,
    quality: String,
    cancelled: Arc<AtomicBool>,
    child: Arc<Mutex<Option<CommandChild>>>,
) -> JobDone {
    if cancelled.load(Ordering::SeqCst) {
        return JobDone {
            id,
            ok: false,
            error: Some("Cancelado".into()),
            output_path: None,
        };
    }

    emit_job_progress(&app, &id, 1.0, 0, 0, Some("Preparando…"));

    let probe = probe_path(&app, &input).await;
    let result = if mode == "audio" {
        convert_audio(
            &app, &id, &input, &output, &format, &quality, &probe, cancelled, child,
        )
        .await
    } else {
        convert_subs(
            &app, &id, &input, &output, &format, &probe, cancelled, child,
        )
        .await
    };

    match result {
        Ok(()) => JobDone {
            id,
            ok: true,
            error: None,
            output_path: Some(output.to_string_lossy().into()),
        },
        Err(error) => {
            let _ = std::fs::remove_file(tmp_path(&output));
            JobDone {
                id,
                ok: false,
                error: Some(error),
                output_path: None,
            }
        }
    }
}

fn tmp_path(output: &Path) -> std::path::PathBuf {
    // FFmpeg elige el muxer por la extensión: `.wav.godtmp` falla con "Invalid argument".
    match output.extension().and_then(|e| e.to_str()) {
        Some(ext) => output.with_extension(format!("godtmp.{ext}")),
        None => {
            let mut tmp = output.as_os_str().to_os_string();
            tmp.push(".godtmp.bin");
            std::path::PathBuf::from(tmp)
        }
    }
}

async fn convert_audio(
    app: &AppHandle,
    id: &str,
    input: &str,
    output: &Path,
    format: &str,
    quality: &str,
    probe: &ProbeResult,
    cancelled: Arc<AtomicBool>,
    child: Arc<Mutex<Option<CommandChild>>>,
) -> Result<(), String> {
    if !probe.has_audio && probe.kind != "audio" && probe.kind != "video" {
        return Err("El archivo no contiene una pista de audio.".into());
    }
    let tmp = tmp_path(output);
    let _ = std::fs::remove_file(&tmp);
    let mut args = vec!["-y".into(), "-i".into(), input.to_string()];
    args.extend(audio::encode_args(format, quality)?);
    args.extend(["-f".into(), audio::muxer(format)?.into()]);
    args.push(tmp.to_string_lossy().into_owned());

    run_ffmpeg_progress(app, args, probe.duration_ms, id, cancelled, child).await?;
    finalize(tmp, output)
}

async fn convert_subs(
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
        emit_job_progress(app, id, 2.0, 0, 0, Some("Leyendo subtítulos de imagen…"));
        let sup_bytes = if is_container || probe.kind == "video" {
            extract_bitmap_sup(app, id, input, probe, cancelled.clone(), child).await?
        } else {
            std::fs::read(input).map_err(|e| format!("No se pudo leer el SUP: {e}"))?
        };
        if cancelled.load(Ordering::SeqCst) {
            return Err("Cancelado".into());
        }
        emit_job_progress(app, id, 3.0, 0, 0, Some(crate::pgs_ocr::STAGE_DECODE));
        let duration_ms = probe.duration_ms;
        let text_lang = crate::ocr_packs::bitmap_sub_language(app, input).await;
        let language = crate::pgs_ocr::resolve_language(
            text_lang.as_deref(),
            &crate::pgs_ocr::installed_languages(),
        );
        let Some(engine_tag) = language.engine_tag().map(ToOwned::to_owned) else {
            return Err(match &language {
                crate::pgs_ocr::OcrLanguage::Missing { wanted }
                    if crate::ocr_packs::is_installable(wanted) =>
                {
                    "Falta el paquete OCR de este idioma; conviértelo de nuevo e instálalo cuando la app lo pida."
                        .into()
                }
                _ => "Windows no tiene OCR para el idioma de estos subtítulos.".into(),
            });
        };
        let emitter = crate::pgs_ocr::JobEmitter::new(app, id, duration_ms);
        let cancelled_ocr = cancelled.clone();
        let cues = tauri::async_runtime::spawn_blocking(move || {
            crate::pgs_ocr::ocr_sup_to_cues(
                &sup_bytes,
                duration_ms,
                &cancelled_ocr,
                &engine_tag,
                text_lang.as_deref(),
                &|percent, encoded_ms, stage, force| emitter.emit(percent, encoded_ms, stage, force),
            )
        })
        .await
        .map_err(|e| format!("El OCR se interrumpió: {e}"))??;
        let body = subs::write_format(&cues, format)?;
        let tmp = tmp_path(output);
        std::fs::write(&tmp, body).map_err(|e| format!("No se pudo escribir el temporal: {e}"))?;
        return finalize(tmp, output);
    }

    let source_text = if is_container || (probe.kind == "video" && probe.has_text_subs) {
        extract_subs_to_bytes(app, id, input, probe, cancelled.clone(), child).await?
    } else {
        std::fs::read(input).map_err(|e| format!("No se pudo leer el subtítulo: {e}"))?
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

    let cues = subs::parse_bytes(&source_text, &sniff_ext)?;
    if cues.is_empty() {
        return Err("No se encontraron cues de subtítulo en el archivo.".into());
    }
    let body = subs::write_format(&cues, format)?;
    let tmp = tmp_path(output);
    std::fs::write(&tmp, body).map_err(|e| format!("No se pudo escribir el temporal: {e}"))?;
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
    let bytes = std::fs::read(&tmp).map_err(|e| format!("No se pudo extraer el PGS: {e}"))?;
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
            let bytes = std::fs::read(&tmp)
                .map_err(|e| format!("No se pudo leer el subtítulo extraído: {e}"))?;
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

fn finalize(tmp: std::path::PathBuf, output: &Path) -> Result<(), String> {
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("No se pudo crear la carpeta de salida: {e}"))?;
    }
    if output.exists() {
        let _ = std::fs::remove_file(output);
    }
    std::fs::rename(&tmp, output).or_else(|_| {
        std::fs::copy(&tmp, output)
            .map(|_| {
                let _ = std::fs::remove_file(&tmp);
            })
            .map_err(|e| format!("No se pudo guardar el archivo de salida: {e}"))
    })?;
    Ok(())
}

fn emit_job_progress(
    app: &AppHandle,
    id: &str,
    percent: f32,
    encoded_ms: i64,
    elapsed_secs: u64,
    stage: Option<&str>,
) {
    let _ = app.emit(
        "job-progress",
        JobProgress {
            id: id.to_string(),
            percent,
            eta_secs: None,
            encoded_ms,
            elapsed_secs,
            stage: stage.map(|s| s.to_string()),
        },
    );
}

pub fn started_job(id: String, input: String, output: std::path::PathBuf) -> JobStarted {
    JobStarted {
        id,
        input,
        output: output.to_string_lossy().into(),
    }
}
