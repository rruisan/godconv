mod archives;
mod audio;
mod downloads;
mod ffmpeg;
mod jobs;
mod media;
mod ocr_packs;
mod paths;
mod pgs_decode;
mod pgs_ocr;
mod probe;
mod selective_storage;
mod subs;
mod tracks;
mod types;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

use downloads::DownloadHub;
use jobs::{output_path_for, run_job, started_job, validate_request, JobControl};
use media::MediaHub;
use probe::probe_path;
use types::{JobStarted, ProbeResult, StartJobsRequest};

pub struct AppState {
    controls: Mutex<HashMap<String, JobControl>>,
    gate: Arc<tokio::sync::Semaphore>,
    pub downloads: tokio::sync::Mutex<DownloadHub>,
    pub media: tokio::sync::Mutex<MediaHub>,
}

impl AppState {
    fn new() -> Self {
        Self {
            controls: Mutex::new(HashMap::new()),
            gate: Arc::new(tokio::sync::Semaphore::new(2)),
            downloads: tokio::sync::Mutex::new(DownloadHub::new()),
            media: tokio::sync::Mutex::new(MediaHub::new()),
        }
    }
}

#[tauri::command]
async fn probe_paths(app: AppHandle, paths: Vec<String>) -> Result<Vec<ProbeResult>, String> {
    let mut out = Vec::with_capacity(paths.len());
    for path in paths {
        out.push(probe_path(&app, &path).await);
    }
    Ok(out)
}

#[tauri::command]
async fn start_jobs(
    app: AppHandle,
    state: State<'_, AppState>,
    req: StartJobsRequest,
) -> Result<Vec<JobStarted>, String> {
    validate_request(&req)?;
    let mut started = Vec::new();
    for file in &req.files {
        let id = Uuid::new_v4().to_string();
        let output = output_path_for(file, &req.output_dir, &req.mode, &req.output_format)?;
        let cancelled = Arc::new(AtomicBool::new(false));
        let child = Arc::new(Mutex::new(None));
        {
            let mut map = state
                .controls
                .lock()
                .map_err(|_| "Estado interno bloqueado")?;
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
        let gate = state.gate.clone();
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
                if let Ok(mut map) = state.controls.lock() {
                    map.remove(&id);
                }
            }
            let _ = app2.emit("job-done", done);
        });
    }
    Ok(started)
}

#[tauri::command]
fn cancel_job(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let map = state
        .controls
        .lock()
        .map_err(|_| "Estado interno bloqueado")?;
    if let Some(ctrl) = map.get(&id) {
        ctrl.cancelled.store(true, Ordering::SeqCst);
        ffmpeg::kill_child(&ctrl.child);
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .manage(AppState::new())
        .setup(|app| {
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                downloads::initialize(handle.clone()).await;
                media::initialize(handle).await;
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            probe_paths,
            start_jobs,
            cancel_job,
            downloads::downloads_snapshot,
            downloads::downloads_set_dir,
            downloads::torrent_locate_files,
            downloads::downloads_add,
            downloads::torrent_add,
            downloads::torrent_prepare,
            downloads::torrent_prepare_status,
            downloads::torrent_prepare_cancel,
            downloads::torrent_commit,
            downloads::torrent_pause,
            downloads::torrent_start,
            downloads::torrent_forget,
            downloads::torrent_delete,
            downloads::torrent_set_files,
            downloads::torrent_extract_tracks,
            downloads::download_file_tracks,
            downloads::downloads_ocr_decline,
            ocr_packs::ocr_packs_status,
            ocr_packs::ocr_packs_install,
            ocr_packs::ocr_packs_for_files,
            ocr_packs::ocr_packs_precheck,
            ocr_packs::ocr_packs_cancel,
            probe::probe_media_streams,
            media::media_pause,
            media::media_start,
            media::media_forget,
            media::media_delete,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
