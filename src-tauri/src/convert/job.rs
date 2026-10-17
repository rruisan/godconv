use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::convert::audio_job::convert_audio;
use crate::convert::model::{JobDone, JobStarted, StartJobsRequest};
use crate::convert::output::tmp_path;
use crate::convert::progress::emit_job_progress;
use crate::convert::subtitle_job::convert_subs;
use crate::probe::probe_path;
use tauri::AppHandle;
use tauri_plugin_shell::process::CommandChild;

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

pub fn started_job(id: String, input: String, output: std::path::PathBuf) -> JobStarted {
    JobStarted {
        id,
        input,
        output: output.to_string_lossy().into(),
    }
}
