//! Ciclo de vida de una descarga web: alta, cola, pausa, reanudación y borrado.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::app::AppState;
use crate::downloads::media::hub::{MediaHandle, MediaJobState};
use crate::downloads::media::persist::persist;
use crate::downloads::media::recovery::{
    looks_like_file_lock_error, recover_locked_output, with_temp_component,
};
use crate::downloads::media::source::{display_name_from_url, normalize_media_url};
use crate::downloads::media::ytdlp::runner::download_with_ytdlp;
use crate::downloads::model::{DownloadItem, MediaDownloadOptions};
use crate::downloads::postprocess::unpack::kick_archive_jobs;
use tauri::{AppHandle, Manager};

pub async fn snapshot_items(state: &AppState) -> (Vec<DownloadItem>, u64) {
    let handles = {
        let hub = state.media.lock().await;
        let mut pairs = hub
            .jobs
            .iter()
            .map(|(id, handle)| (*id, handle.clone()))
            .collect::<Vec<_>>();
        pairs.sort_by_key(|(id, _)| *id);
        pairs.into_iter().map(|(_, h)| h).collect::<Vec<_>>()
    };
    let mut items = Vec::with_capacity(handles.len());
    let mut down_speed = 0u64;
    for handle in handles {
        let snap = handle.state.lock().await;
        down_speed = down_speed.saturating_add(snap.down_speed);
        items.push(snap.to_item());
    }
    (items, down_speed)
}

pub async fn add(
    app: AppHandle,
    state: &AppState,
    url: String,
    output_dir: String,
    options: MediaDownloadOptions,
) -> Result<DownloadItem, String> {
    let url = normalize_media_url(&url);
    if url.trim().is_empty() {
        return Err("Pega un enlace de vídeo.".into());
    }
    std::fs::create_dir_all(&output_dir)
        .map_err(|e| format!("No se pudo crear la carpeta de salida: {e}"))?;

    let handle = {
        let mut hub = state.media.lock().await;
        let id = hub.next_id;
        hub.next_id += 1;
        let handle = Arc::new(MediaHandle {
            cancelled: Arc::new(AtomicBool::new(false)),
            child: Arc::new(Mutex::new(None)),
            state: tokio::sync::Mutex::new(MediaJobState {
                id,
                url: url.clone(),
                name: display_name_from_url(&url),
                status: "queued".into(),
                percent: 0.0,
                downloaded_bytes: 0,
                total_bytes: 0,
                down_speed: 0,
                eta_secs: None,
                error: None,
                output_dir: output_dir.clone(),
                files: Vec::new(),
                options,
                playlist_index: 0,
                playlist_count: 0,
            }),
        });
        hub.jobs.insert(id, handle.clone());
        handle
    };

    persist(&app, state).await;
    spawn_job(app, handle.clone());
    let item = handle.state.lock().await.to_item();
    Ok(item)
}

fn spawn_job(app: AppHandle, handle: Arc<MediaHandle>) {
    tauri::async_runtime::spawn(async move {
        run_job(app, handle).await;
    });
}

async fn run_job(app: AppHandle, handle: Arc<MediaHandle>) {
    let gate = {
        let state = app.state::<AppState>();
        let hub = state.media.lock().await;
        hub.gate.clone()
    };

    {
        let mut snap = handle.state.lock().await;
        if handle.cancelled.load(Ordering::SeqCst) {
            snap.status = "paused".into();
            snap.down_speed = 0;
            return;
        }
        snap.status = "queued".into();
        snap.error = None;
        snap.down_speed = 0;
    }

    let _permit = gate.acquire().await;
    if handle.cancelled.load(Ordering::SeqCst) {
        let mut snap = handle.state.lock().await;
        snap.status = "paused".into();
        return;
    }

    {
        let mut snap = handle.state.lock().await;
        snap.status = "checking".into();
    }

    let result = download_with_ytdlp(&app, &handle).await;
    {
        let mut snap = handle.state.lock().await;
        snap.down_speed = 0;
        snap.eta_secs = None;
        match result {
            Ok(()) => {
                snap.status = "done".into();
                snap.percent = 100.0;
                snap.error = None;
                if snap.total_bytes > 0 {
                    snap.downloaded_bytes = snap.total_bytes;
                }
            }
            Err(err) => {
                if handle.cancelled.load(Ordering::SeqCst) {
                    snap.status = "paused".into();
                    snap.error = None;
                } else {
                    snap.status = "error".into();
                    snap.error = Some(err);
                }
            }
        }
    }

    let item = handle.state.lock().await.to_item();
    if item.status == "done" {
        kick_archive_jobs(&app, std::slice::from_ref(&item)).await;
    }

    if let Some(state) = app.try_state::<AppState>() {
        persist(&app, &*state).await;
    }
}

pub(super) fn kill_job(handle: &MediaHandle) {
    if let Ok(mut guard) = handle.child.lock() {
        if let Some(child) = guard.take() {
            let pid = child.pid();
            let _ = child.kill();
            #[cfg(windows)]
            {
                let _ = std::process::Command::new("taskkill")
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
            }
            #[cfg(not(windows))]
            let _ = pid;
        }
    }
}

pub async fn pause(app: &AppHandle, state: &AppState, id: u32) -> Result<(), String> {
    let handle = require_job(state, id).await?;
    handle.cancelled.store(true, Ordering::SeqCst);
    kill_job(&handle);
    {
        let mut snap = handle.state.lock().await;
        if snap.status != "done" && snap.status != "error" {
            snap.status = "paused".into();
            snap.down_speed = 0;
            snap.eta_secs = None;
        }
    }
    persist(app, state).await;
    Ok(())
}

pub async fn start(app: AppHandle, state: &AppState, id: u32) -> Result<(), String> {
    let handle = require_job(state, id).await?;
    {
        let snap = handle.state.lock().await;
        if snap.status == "downloading" || snap.status == "queued" || snap.status == "checking" {
            return Ok(());
        }
        if snap.status == "done" {
            return Err("Esta descarga ya está completada.".into());
        }
    }

    let previous_error = {
        let snap = handle.state.lock().await;
        snap.error.clone().unwrap_or_default()
    };
    if looks_like_file_lock_error(&previous_error)
        && recover_locked_output(&handle, &previous_error).await
    {
        {
            let mut snap = handle.state.lock().await;
            snap.status = "done".into();
            snap.percent = 100.0;
            snap.error = None;
            snap.down_speed = 0;
            snap.eta_secs = None;
            if snap.total_bytes > 0 {
                snap.downloaded_bytes = snap.total_bytes;
            }
        }
        persist(&app, state).await;
        return Ok(());
    }

    handle.cancelled.store(false, Ordering::SeqCst);
    {
        let mut snap = handle.state.lock().await;
        snap.status = "queued".into();
        snap.error = None;
    }
    persist(&app, state).await;
    spawn_job(app, handle);
    Ok(())
}

pub async fn forget(app: AppHandle, state: &AppState, id: u32) -> Result<(), String> {
    let handle = {
        let mut hub = state.media.lock().await;
        hub.jobs
            .remove(&id)
            .ok_or_else(|| "No encuentro esa descarga.".to_string())?
    };
    handle.cancelled.store(true, Ordering::SeqCst);
    kill_job(&handle);
    persist(&app, state).await;
    Ok(())
}

pub async fn delete(app: AppHandle, state: &AppState, id: u32) -> Result<(), String> {
    let handle = {
        let mut hub = state.media.lock().await;
        hub.jobs
            .remove(&id)
            .ok_or_else(|| "No encuentro esa descarga.".to_string())?
    };
    handle.cancelled.store(true, Ordering::SeqCst);
    kill_job(&handle);
    let snap = handle.state.lock().await;
    remove_job_files(&snap);
    drop(snap);
    persist(&app, state).await;
    Ok(())
}

fn remove_job_files(snap: &MediaJobState) {
    let out = PathBuf::from(&snap.output_dir);
    for file in &snap.files {
        let path = if Path::new(&file.name).is_absolute() {
            PathBuf::from(&file.name)
        } else {
            out.join(&file.name)
        };
        remove_with_parts(&path, &out);
    }
}

fn remove_with_parts(path: &Path, output_dir: &Path) {
    if !path.starts_with(output_dir) {
        return;
    }
    let _ = std::fs::remove_file(path);
    let mut part = OsString::from(path.as_os_str());
    part.push(".part");
    let _ = std::fs::remove_file(Path::new(&part));
    let mut ytdl = OsString::from(path.as_os_str());
    ytdl.push(".ytdl");
    let _ = std::fs::remove_file(Path::new(&ytdl));
    if let Some(temp) = with_temp_component(path) {
        let _ = std::fs::remove_file(temp);
    }
}

async fn require_job(state: &AppState, id: u32) -> Result<Arc<MediaHandle>, String> {
    let hub = state.media.lock().await;
    hub.jobs
        .get(&id)
        .cloned()
        .ok_or_else(|| "No encuentro esa descarga.".into())
}
