//! Dónde se guardan las cosas: carpeta de descargas y archivos de estado.

use std::path::{Path, PathBuf};

use crate::app::AppState;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

const CONFIG_FILE: &str = "downloads.json";
pub(super) const EXTRACT_FILE: &str = "torrent-extracts.json";
pub(super) const UNPACKED_FILE: &str = "unpacked-archives.json";
pub(super) const COMPLETE_FILE: &str = "torrent-complete.json";
pub(super) const OCR_DECLINED_FILE: &str = "ocr-declined.json";

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DownloadsConfig {
    download_dir: Option<String>,
}

pub(super) fn app_data_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("godconv"))
}

pub(super) fn persist_folder(app: &AppHandle) -> PathBuf {
    app_data_dir(app).join("torrents")
}

fn config_path(app: &AppHandle) -> PathBuf {
    app_data_dir(app).join(CONFIG_FILE)
}

fn default_download_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .download_dir()
        .unwrap_or_else(|_| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
        .join("godconv")
}

pub(super) fn load_download_dir(app: &AppHandle) -> PathBuf {
    let path = config_path(app);
    if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(cfg) = serde_json::from_str::<DownloadsConfig>(&raw) {
            if let Some(dir) = cfg.download_dir {
                let trimmed = dir.trim();
                if !trimmed.is_empty() {
                    return PathBuf::from(trimmed);
                }
            }
        }
    }
    default_download_dir(app)
}

pub(super) fn save_download_dir(app: &AppHandle, dir: &Path) -> Result<(), String> {
    if let Some(parent) = config_path(app).parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let cfg = DownloadsConfig {
        download_dir: Some(dir.to_string_lossy().into_owned()),
    };
    std::fs::write(
        config_path(app),
        serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

pub(super) async fn resolve_output_folder(state: &AppState, output_dir: Option<&str>) -> String {
    let hub = state.downloads.lock().await;
    output_dir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| hub.download_dir.to_string_lossy().into_owned())
}
