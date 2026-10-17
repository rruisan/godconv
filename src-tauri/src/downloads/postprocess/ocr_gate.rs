//! Extracciones que esperan a que el usuario instale (o rechace) paquetes OCR.

use std::path::PathBuf;

use librqbit::api::ApiTorrentListOpts;
use tauri::{AppHandle, Manager};

use crate::app::AppState;
use crate::downloads::model::DownloadItem;
use crate::downloads::postprocess::extract::kick_pending_extracts;
use crate::downloads::torrent::mapping::map_item;
use crate::downloads::torrent::queries::fill_torrent_files;
use crate::downloads::torrent::session::require_api;
use crate::ocr;
use crate::ocr::packs::{OcrInstallStatus, OcrPackOffer};
use crate::tracks;

pub(super) async fn missing_ocr_packs(app: &AppHandle, videos: &[PathBuf]) -> Vec<OcrPackOffer> {
    let langs = tracks::pgs_languages(app, videos).await;
    if langs.is_empty() {
        return Vec::new();
    }
    let installed = tauri::async_runtime::spawn_blocking(ocr::installed_languages)
        .await
        .unwrap_or_default();
    ocr::packs::offers_for(&langs, &installed)
}

/// Tras instalar (o fallar al instalar) paquetes OCR, las extracciones en espera siguen.
pub async fn after_ocr_install(app: &AppHandle, status: &OcrInstallStatus) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    {
        let mut hub = state.downloads.lock().await;
        for cap in &status.installed {
            hub.ocr_declined.remove(cap);
        }
        hub.save_ocr_declined();
        // También los instalados: si Windows no los expone hasta reiniciar, no volver a preguntar.
        hub.ocr_skip
            .extend(status.failed.iter().chain(&status.installed).cloned());
        hub.release_ocr_waits();
    }
    resume_extracts(app).await;
}

pub(crate) async fn resume_extracts(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let Ok(api) = require_api(&state).await else {
        return;
    };
    let mut items: Vec<DownloadItem> = api
        .api_torrent_list_ext(ApiTorrentListOpts { with_stats: true })
        .torrents
        .into_iter()
        .map(map_item)
        .collect();
    for item in &mut items {
        fill_torrent_files(&api, item);
    }
    kick_pending_extracts(app, &items).await;
}
