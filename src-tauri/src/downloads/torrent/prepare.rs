//! Vista previa de un torrent: lee sus metadatos sin crear nada en disco.

use crate::app::AppState;
use crate::downloads::files::remove_empty_dir;
use crate::downloads::model::{DownloadItem, TorrentPrepareStatus};
use crate::downloads::torrent::add::torrent_add_opts;
use crate::downloads::torrent::mapping::map_item;
use crate::downloads::torrent::session::{require_api, torrent_id};
use crate::downloads::torrent::source::parse_add_source;
use librqbit::api::Api;

pub(crate) struct TorrentPrepare {
    pub(super) cancelled: bool,
    pub(super) engine_id: Option<u32>,
    pub(super) item: Option<DownloadItem>,
    pub(super) error: Option<String>,
    pub(super) output_dir: String,
    pub(super) source: String,
}

pub(super) fn prepare_status(token: &str, job: &TorrentPrepare) -> TorrentPrepareStatus {
    if let Some(err) = job.error.clone() {
        return TorrentPrepareStatus {
            token: token.to_string(),
            phase: "error".into(),
            error: Some(err),
            item: None,
        };
    }
    if job.cancelled && job.item.is_none() {
        return TorrentPrepareStatus {
            token: token.to_string(),
            phase: "cancelled".into(),
            error: None,
            item: None,
        };
    }
    if let Some(item) = job.item.clone() {
        return TorrentPrepareStatus {
            token: token.to_string(),
            phase: "ready".into(),
            error: None,
            item: Some(item),
        };
    }
    TorrentPrepareStatus {
        token: token.to_string(),
        phase: "resolving".into(),
        error: None,
        item: None,
    }
}

pub(super) async fn finish_prepare(
    state: &AppState,
    token: &str,
    result: Result<DownloadItem, String>,
) {
    match result {
        Ok(item) => {
            let mut hub = state.downloads.lock().await;
            let cancelled = hub
                .prepares
                .get(token)
                .map(|job| job.cancelled)
                .unwrap_or(true);
            if cancelled || !hub.prepares.contains_key(token) {
                hub.prepares.remove(token);
            } else if let Some(job) = hub.prepares.get_mut(token) {
                job.engine_id = None;
                job.output_dir = item.output_dir.clone();
                job.item = Some(item);
            }
        }
        Err(err) => {
            let mut hub = state.downloads.lock().await;
            let cancelled = hub
                .prepares
                .get(token)
                .map(|job| job.cancelled)
                .unwrap_or(true);
            if cancelled {
                hub.prepares.remove(token);
            } else if let Some(job) = hub.prepares.get_mut(token) {
                job.error = Some(err);
            }
        }
    }
}

pub(super) async fn list_torrent_files(
    api: &Api,
    source: &str,
    output_folder: &str,
) -> Result<DownloadItem, String> {
    let add = parse_add_source(source)?;
    let added = api
        .api_add_torrent(
            add,
            Some(torrent_add_opts(
                output_folder.to_string(),
                None,
                true,
                true,
            )),
        )
        .await
        .map_err(|e| e.to_string())?;
    Ok(map_item(added.details))
}

pub(super) async fn discard_staged_torrent(state: &AppState, id: u32, output_dir: &str) {
    if let Ok(api) = require_api(state).await {
        if api.api_torrent_action_delete(torrent_id(id)).await.is_err() {
            let _ = api.api_torrent_action_forget(torrent_id(id)).await;
        }
    }
    remove_empty_dir(output_dir);
}

pub(super) async fn prepare_still_uses(state: &AppState, engine_id: u32) -> bool {
    let hub = state.downloads.lock().await;
    hub.prepares
        .values()
        .any(|job| job.engine_id == Some(engine_id))
}
