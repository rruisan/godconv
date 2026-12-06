//! Dónde se guardan las cosas: carpeta de descargas y archivos de estado.

use std::path::{Path, PathBuf};

use crate::app::AppState;
use crate::integrity::Depth;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

const CONFIG_FILE: &str = "downloads.json";
pub(super) const EXTRACT_FILE: &str = "torrent-extracts.json";
pub(super) const UNPACKED_FILE: &str = "unpacked-archives.json";
pub(super) const COMPLETE_FILE: &str = "torrent-complete.json";
pub(super) const OCR_DECLINED_FILE: &str = "ocr-declined.json";
pub(super) const INTEGRITY_FILE: &str = "download-integrity.json";

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DownloadsConfig {
    download_dir: Option<String>,
    /// Nivel de la comprobación al terminar cada descarga (`off` para no hacerla).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    auto_verify: Option<String>,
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

fn read_config(app: &AppHandle) -> DownloadsConfig {
    std::fs::read_to_string(config_path(app))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Cambia solo lo que toca `edit` y conserva el resto de la configuración.
fn update_config(app: &AppHandle, edit: impl FnOnce(&mut DownloadsConfig)) -> Result<(), String> {
    let path = config_path(app);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut cfg = read_config(app);
    edit(&mut cfg);
    std::fs::write(
        path,
        serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

pub(super) fn load_download_dir(app: &AppHandle) -> PathBuf {
    read_config(app)
        .download_dir
        .map(|dir| dir.trim().to_string())
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| default_download_dir(app))
}

pub(super) fn save_download_dir(app: &AppHandle, dir: &Path) -> Result<(), String> {
    let dir = dir.to_string_lossy().into_owned();
    update_config(app, |cfg| cfg.download_dir = Some(dir))
}

/// `None` = sin comprobación automática. Sin ajuste guardado: nivel normal.
pub(crate) fn parse_auto_verify(value: &str) -> Option<Depth> {
    match value.trim().to_ascii_lowercase().as_str() {
        "off" | "no" | "none" | "desactivada" => None,
        other => Some(Depth::parse(other)),
    }
}

pub(crate) fn auto_verify_label(level: Option<Depth>) -> &'static str {
    match level {
        None => "off",
        Some(Depth::Quick) => "quick",
        Some(Depth::Standard) => "standard",
        Some(Depth::Thorough) => "thorough",
    }
}

pub(super) fn load_auto_verify(app: &AppHandle) -> Option<Depth> {
    read_config(app)
        .auto_verify
        .map_or(Some(Depth::Standard), |value| parse_auto_verify(&value))
}

pub(super) fn save_auto_verify(app: &AppHandle, level: Option<Depth>) -> Result<(), String> {
    update_config(app, |cfg| {
        cfg.auto_verify = Some(auto_verify_label(level).into())
    })
}

pub(super) async fn resolve_output_folder(state: &AppState, output_dir: Option<&str>) -> String {
    let hub = state.downloads.lock().await;
    output_dir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| hub.download_dir.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_verify_levels_round_trip() {
        for label in ["off", "quick", "standard", "thorough"] {
            assert_eq!(auto_verify_label(parse_auto_verify(label)), label);
        }
        assert_eq!(parse_auto_verify("OFF"), None);
        assert_eq!(parse_auto_verify("algo raro"), Some(Depth::Standard));
    }

    #[test]
    fn old_config_without_level_still_reads() {
        let cfg: DownloadsConfig = serde_json::from_str(r#"{"downloadDir":"J:/x"}"#).unwrap();
        assert_eq!(cfg.download_dir.as_deref(), Some("J:/x"));
        assert!(cfg.auto_verify.is_none());
    }
}
