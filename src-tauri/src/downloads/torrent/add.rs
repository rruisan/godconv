use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use librqbit::api::Api;
use librqbit::{AddTorrentOptions, PeerConnectionOptions};

use crate::app::AppState;
use crate::downloads::model::{DownloadItem, TorrentDownloadOptions};
use crate::downloads::postprocess::records::apply_extract;
use crate::downloads::torrent::layout::hide_extra_files;
use crate::downloads::torrent::mapping::map_item;
use crate::downloads::torrent::prepare::list_torrent_files;
use crate::downloads::torrent::queries::{
    existing_engine_ids, fill_torrent_files, find_torrent_by_hash, reload_torrent_item,
};
use crate::downloads::torrent::selection::{selected_file_indexes, wait_and_update_only_files};
use crate::downloads::torrent::session::{require_api, torrent_id};
use crate::downloads::torrent::source::{is_strong_title, parse_add_source};
use crate::shared::paths;
use crate::tracks;

pub(super) fn torrent_add_opts(
    output_folder: String,
    only_files: Option<Vec<usize>>,
    paused: bool,
    list_only: bool,
) -> AddTorrentOptions {
    AddTorrentOptions {
        overwrite: true,
        paused,
        list_only,
        output_folder: Some(output_folder),
        only_files,
        peer_opts: Some(PeerConnectionOptions {
            connect_timeout: Some(Duration::from_secs(20)),
            read_write_timeout: Some(Duration::from_secs(20)),
            keep_alive_interval: Some(Duration::from_secs(20)),
        }),
        peer_limit: Some(200),
        ..Default::default()
    }
}

/// Por qué no se pudo añadir un torrent. `AlreadyQueued` permite adoptar el que ya está
/// sin mirar el texto del mensaje (que depende del idioma).
pub(super) enum StageError {
    AlreadyQueued,
    Failed(String),
}

impl From<String> for StageError {
    fn from(err: String) -> Self {
        StageError::Failed(err)
    }
}

impl From<StageError> for String {
    fn from(err: StageError) -> Self {
        match err {
            StageError::AlreadyQueued => tr!(
                "Ese torrent ya está en la cola.",
                "That torrent is already in the queue."
            ),
            StageError::Failed(msg) => msg,
        }
    }
}

pub(super) async fn stage_torrent_add(
    state: &AppState,
    source: &str,
    output_folder: String,
    only_files: Option<Vec<usize>>,
    start: bool,
) -> Result<DownloadItem, StageError> {
    let api = require_api(state).await?;
    let add = parse_add_source(source)?;
    if !output_folder.trim().is_empty() {
        std::fs::create_dir_all(&output_folder).map_err(|e| {
            tr!(
                "No se pudo crear la carpeta de salida: {e}",
                "Couldn't create the output folder: {e}"
            )
        })?;
    }
    let before = existing_engine_ids(&api);
    let added = api
        .api_add_torrent(
            add,
            // Si se añade en pausa y se arranca después, un `start` que llegue mientras
            // el motor aún comprueba los archivos no hace nada y el torrent se queda parado.
            Some(torrent_add_opts(output_folder, only_files, !start, false)),
        )
        .await
        .map_err(|e| e.to_string())?;
    let id = added.id.or(added.details.id).ok_or_else(|| {
        tr!(
            "El motor no devolvió un id de torrent.",
            "The engine didn't return a torrent id."
        )
    })?;
    let engine_id = u32::try_from(id)
        .map_err(|_| tr!("Id de torrent demasiado grande.", "Torrent id too large."))?;
    if before.contains(&engine_id) {
        return Err(StageError::AlreadyQueued);
    }
    let mut details = added.details;
    details.id = Some(id);
    if details.stats.is_none() {
        if let Ok(stats) = api.api_stats_v1(torrent_id(engine_id)) {
            details.stats = Some(stats);
        }
    }
    let mut item = map_item(details);
    item.engine_id = engine_id;
    fill_torrent_files(&api, &mut item);
    hide_extra_files(&item);
    Ok(item)
}

pub(super) async fn start_if_needed(api: &Api, id: u32) -> Result<(), String> {
    if let Err(err) = api.api_torrent_action_start(torrent_id(id)).await {
        let msg = err.to_string();
        if !msg.to_ascii_lowercase().contains("already live") {
            return Err(msg);
        }
    }
    Ok(())
}

pub(super) async fn adopt_selected_files(
    state: &AppState,
    source: &str,
    output_dir: &str,
    only: &[usize],
    info_hash: Option<&str>,
    start: bool,
) -> Result<DownloadItem, String> {
    if let Some(hash) = info_hash.filter(|hash| !hash.is_empty()) {
        if let Some(existing) = find_torrent_by_hash(state, hash).await? {
            let api = require_api(state).await?;
            let set: HashSet<usize> = only.iter().copied().collect();
            wait_and_update_only_files(&api, existing.engine_id, &set).await?;
            if start {
                start_if_needed(&api, existing.engine_id).await?;
            }
            return reload_torrent_item(&api, existing.engine_id);
        }
    }
    let mut item = stage_torrent_add(
        state,
        source,
        output_dir.to_string(),
        Some(only.to_vec()),
        start,
    )
    .await?;
    if start {
        let api = require_api(state).await?;
        start_if_needed(&api, item.engine_id).await?;
        item = reload_torrent_item(&api, item.engine_id).unwrap_or(item);
    }
    Ok(item)
}

pub(crate) async fn torrent_add_inner(
    state: &AppState,
    source: String,
    output_folder: String,
    opts: TorrentDownloadOptions,
) -> Result<DownloadItem, String> {
    let api = require_api(state).await?;
    let listed = list_torrent_files(&api, &source, &output_folder).await?;
    let title = opts
        .sub_folder
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .filter(|name| is_strong_title(name))
        .unwrap_or_else(|| listed.name.clone());
    let folder = paths::titled_dir(Path::new(&output_folder), &title);
    let folder_str = folder.to_string_lossy().into_owned();
    let only = selected_file_indexes(&listed.files, &opts);
    let should_run = !opts.start_paused || opts.auto_start;
    let mut item = stage_torrent_add(state, &source, folder_str, only, should_run).await?;
    if should_run {
        start_if_needed(&api, item.engine_id).await?;
        item = reload_torrent_item(&api, item.engine_id).unwrap_or(item);
    }
    if tracks::wants_mode(&opts.extract_audio) || tracks::wants_mode(&opts.extract_subtitles) {
        let mut hub = state.downloads.lock().await;
        hub.remember_extract(
            &item.info_hash,
            &opts.extract_audio,
            &opts.extract_subtitles,
            &opts.extract_audio_quality,
        );
        apply_extract(&mut item, &hub.extracts);
    }
    Ok(item)
}
