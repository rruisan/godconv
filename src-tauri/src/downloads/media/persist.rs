//! Las descargas web sobreviven a un reinicio de la app (`media-jobs.json`).

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use crate::app::AppState;
use crate::downloads::media::hub::{MediaHandle, MediaJobState};
use crate::downloads::model::{DownloadFile, MediaDownloadOptions};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

const PERSIST_FILE: &str = "media-jobs.json";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MediaPersist {
    next_id: u32,
    jobs: Vec<MediaPersistJob>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MediaPersistJob {
    id: u32,
    url: String,
    name: String,
    status: String,
    percent: f32,
    downloaded_bytes: u64,
    total_bytes: u64,
    error: Option<String>,
    output_dir: String,
    files: Vec<DownloadFile>,
    #[serde(default)]
    options: MediaDownloadOptions,
}

fn persist_path(app: &AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("godconv"))
        .join(PERSIST_FILE)
}

pub async fn initialize(app: AppHandle) {
    let path = persist_path(&app);
    let persist = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<MediaPersist>(&raw).ok());
    let Some(persist) = persist else {
        return;
    };

    let state = app.state::<AppState>();
    let mut hub = state.media.lock().await;
    hub.next_id = persist.next_id.max(1);
    for job in persist.jobs {
        let mut status = job.status;
        if matches!(
            status.as_str(),
            "downloading" | "queued" | "checking" | "transcribing"
        ) {
            status = "paused".into();
        }
        let id = job.id;
        hub.next_id = hub.next_id.max(id + 1);
        hub.jobs.insert(
            id,
            Arc::new(MediaHandle {
                cancelled: Arc::new(AtomicBool::new(true)),
                child: Arc::new(Mutex::new(None)),
                state: tokio::sync::Mutex::new(MediaJobState {
                    id,
                    url: job.url,
                    name: job.name,
                    status,
                    percent: job.percent,
                    downloaded_bytes: job.downloaded_bytes,
                    total_bytes: job.total_bytes,
                    down_speed: 0,
                    eta_secs: None,
                    error: job.error,
                    output_dir: job.output_dir,
                    files: job.files,
                    options: job.options,
                    stage: None,
                    playlist_index: 0,
                    playlist_count: 0,
                    item: Default::default(),
                }),
            }),
        );
    }
}

pub(super) async fn persist(app: &AppHandle, state: &AppState) {
    let (next_id, handles) = {
        let hub = state.media.lock().await;
        (hub.next_id, hub.jobs.values().cloned().collect::<Vec<_>>())
    };
    let mut jobs = Vec::with_capacity(handles.len());
    for handle in handles {
        let snap = handle.state.lock().await;
        jobs.push(MediaPersistJob {
            id: snap.id,
            url: snap.url.clone(),
            name: snap.name.clone(),
            status: snap.status.clone(),
            percent: snap.percent,
            downloaded_bytes: snap.downloaded_bytes,
            total_bytes: snap.total_bytes,
            error: snap.error.clone(),
            output_dir: snap.output_dir.clone(),
            files: snap.files.clone(),
            options: snap.options.clone(),
        });
    }
    jobs.sort_by_key(|job| job.id);
    let payload = MediaPersist { next_id, jobs };
    let path = persist_path(app);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(raw) = serde_json::to_string_pretty(&payload) {
        let _ = std::fs::write(path, raw);
    }
}
