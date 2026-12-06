use std::collections::HashSet;

use crate::app::AppState;
use crate::downloads::completion::item_is_finished;
use crate::downloads::model::{DownloadFile, DownloadItem};
use crate::downloads::torrent::mapping::map_item;
use crate::downloads::torrent::session::{require_api, torrent_id};
use librqbit::api::{Api, ApiTorrentListOpts};

pub(super) fn existing_engine_ids(api: &Api) -> HashSet<u32> {
    api.api_torrent_list_ext(ApiTorrentListOpts { with_stats: false })
        .torrents
        .into_iter()
        .filter_map(|torrent| torrent.id.map(|id| id as u32))
        .collect()
}

pub(super) fn reload_torrent_item(api: &Api, id: u32) -> Result<DownloadItem, String> {
    let mut item = api
        .api_torrent_list_ext(ApiTorrentListOpts { with_stats: true })
        .torrents
        .into_iter()
        .find(|torrent| torrent.id.map(|value| value as u32) == Some(id))
        .map(map_item)
        .ok_or_else(|| tr!("No encuentro ese torrent.", "Can't find that torrent."))?;
    fill_torrent_files(api, &mut item);
    Ok(item)
}

pub(super) async fn find_torrent_by_hash(
    state: &AppState,
    hash: &str,
) -> Result<Option<DownloadItem>, String> {
    let api = require_api(state).await?;
    let mut found = api
        .api_torrent_list_ext(ApiTorrentListOpts { with_stats: true })
        .torrents
        .into_iter()
        .find(|torrent| torrent.info_hash.eq_ignore_ascii_case(hash))
        .map(map_item);
    if let Some(item) = found.as_mut() {
        fill_torrent_files(&api, item);
    }
    Ok(found)
}

pub(super) fn info_hash_of(api: &Api, id: u32) -> Option<String> {
    api.api_torrent_list_ext(ApiTorrentListOpts { with_stats: false })
        .torrents
        .into_iter()
        .find(|t| t.id.map(|i| i as u32) == Some(id))
        .map(|t| t.info_hash)
}

pub(crate) fn fill_torrent_files(api: &Api, item: &mut DownloadItem) {
    if item.files.is_empty() {
        let Ok(details) = api.api_torrent_details(torrent_id(item.engine_id)) else {
            return;
        };
        item.files = details
            .files
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .map(|(index, file)| DownloadFile {
                index: index as u32,
                name: file.name,
                length: file.length,
                included: file.included,
                downloaded: 0,
            })
            .collect();
        if item.total_bytes == 0 {
            item.total_bytes = item.files.iter().map(|file| file.length).sum();
        }
    }
    let finished = item_is_finished(item);
    if let Ok(stats) = api.api_stats_v1(torrent_id(item.engine_id)) {
        for (index, file) in item.files.iter_mut().enumerate() {
            if let Some(got) = stats.file_progress.get(index) {
                file.downloaded = *got;
            }
            if finished || stats.finished {
                file.downloaded = file.downloaded.max(file.length);
            }
        }
    } else if finished {
        for file in &mut item.files {
            file.downloaded = file.downloaded.max(file.length);
        }
    }
}
