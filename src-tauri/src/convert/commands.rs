use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

use crate::app::AppState;
use crate::convert::job::{run_job, started_job, validate_request};
use crate::convert::model::{JobStarted, StartJobsRequest};
use crate::convert::output::output_path_for;
use crate::convert::queue::JobControl;
use crate::infra::ffmpeg;

#[tauri::command]
pub async fn start_jobs(
    app: AppHandle,
    state: State<'_, AppState>,
    req: StartJobsRequest,
) -> Result<Vec<JobStarted>, String> {
    validate_request(&req)?;
    tracing::info!(
        mode = %req.mode,
        format = %req.output_format,
        files = req.files.len(),
        dir = %req.output_dir,
        "conversión iniciada"
    );
    let mut started = Vec::new();
    for file in &req.files {
        let id = Uuid::new_v4().to_string();
        let output = output_path_for(file, &req.output_dir, &req.mode, &req.output_format)?;
        let cancelled = Arc::new(AtomicBool::new(false));
        let child = Arc::new(Mutex::new(None));
        {
            let mut map = state
                .convert
                .controls
                .lock()
                .map_err(|_| tr_str!("Estado interno bloqueado", "Internal state locked"))?;
            map.insert(
                id.clone(),
                JobControl {
                    cancelled: cancelled.clone(),
                    child: child.clone(),
                },
            );
        }
        started.push(started_job(id.clone(), file.clone(), output.clone()));

        let app2 = app.clone();
        let gate = state.convert.gate.clone();
        let mode = req.mode.clone();
        let format = req.output_format.clone();
        let quality = req.quality.clone();
        let input = file.clone();
        tauri::async_runtime::spawn(async move {
            let _permit = gate.acquire().await;
            let done = run_job(
                app2.clone(),
                id.clone(),
                input,
                output,
                mode,
                format,
                quality,
                cancelled,
                child,
            )
            .await;
            if let Some(state) = app2.try_state::<AppState>() {
                if let Ok(mut map) = state.convert.controls.lock() {
                    map.remove(&id);
                }
            }
            let _ = app2.emit("job-done", done);
        });
    }
    Ok(started)
}

#[tauri::command]
pub fn cancel_job(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let map = state
        .convert
        .controls
        .lock()
        .map_err(|_| tr_str!("Estado interno bloqueado", "Internal state locked"))?;
    if let Some(ctrl) = map.get(&id) {
        tracing::info!(%id, "conversión cancelada");
        ctrl.cancelled.store(true, Ordering::SeqCst);
        ffmpeg::kill_child(&ctrl.child);
    }
    Ok(())
}
