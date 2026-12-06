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
        return Err(tr!(
            "No hay archivos para convertir.",
            "There are no files to convert."
        ));
    }
    if req.output_dir.trim().is_empty() {
        return Err(tr!(
            "Elige una carpeta de salida.",
            "Choose an output folder."
        ));
    }
    if req.mode != "audio" && req.mode != "subtitles" {
        return Err(tr!("Modo no válido.", "Invalid mode."));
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
            integrity: None,
        };
    }

    emit_job_progress(
        &app,
        &id,
        1.0,
        0,
        0,
        Some(tr_str!("Preparando…", "Preparing…")),
    );

    let probe = probe_path(&app, &input).await;
    let cancel_flag = cancelled.clone();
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
        Ok(()) => {
            let stage = tr_str!("Verificando el resultado…", "Verifying the result…");
            emit_job_progress(&app, &id, 99.0, 0, 0, Some(stage));
            let integrity = verify_output(&app, &output, &probe, &cancel_flag).await;
            JobDone {
                id,
                ok: true,
                error: None,
                output_path: Some(output.to_string_lossy().into()),
                integrity,
            }
        }
        Err(error) => {
            let _ = std::fs::remove_file(tmp_path(&output));
            JobDone {
                id,
                ok: false,
                error: Some(error),
                output_path: None,
                integrity: None,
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

/// Decodifica entera la salida y la compara con la duración del original. No falla:
/// si no se puede comprobar, no hay informe.
async fn verify_output(
    app: &AppHandle,
    output: &std::path::Path,
    probe: &crate::probe::ProbeResult,
    cancelled: &AtomicBool,
) -> Option<crate::integrity::IntegrityReport> {
    use crate::integrity::{check_file, compare_duration, CheckOptions, Depth, FileKind};
    let expected = probe
        .duration_ms
        .filter(|d| *d > 0)
        .map(|d| d as f64 / 1000.0);
    let is_sub = crate::integrity::kind_of_path(output) == FileKind::Subtitle;
    let opts = CheckOptions {
        depth: Depth::Standard,
        expected_duration: if is_sub { expected } else { None },
        force: true,
        ..Default::default()
    };
    let mut report = check_file(app, output, &opts, cancelled, &|_, _| {})
        .await
        .ok()?;
    if !is_sub {
        compare_duration(&mut report, expected);
    }
    if report.verdict >= crate::integrity::Verdict::Warning {
        tracing::warn!(file = %report.path, verdict = ?report.verdict, "salida de conversión: {}", report.summary);
    }
    Some(report)
}
