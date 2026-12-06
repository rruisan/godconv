use std::collections::HashSet;
use std::time::Duration;

use librqbit::api::Api;

use crate::downloads::files::{is_sample_file, is_subtitle_file, matches_file_filter};
use crate::downloads::model::{DownloadFile, TorrentDownloadOptions};
use crate::downloads::torrent::layout::hide_extra_files;
use crate::downloads::torrent::queries::reload_torrent_item;
use crate::downloads::torrent::session::torrent_id;
use crate::tracks;

pub(super) fn selected_file_indexes(
    files: &[DownloadFile],
    opts: &TorrentDownloadOptions,
) -> Option<Vec<usize>> {
    if !torrent_needs_file_filter(opts) {
        return None;
    }
    let include_subs = tracks::wants_mode(&opts.extract_subtitles);
    let ids: Vec<usize> = files
        .iter()
        .filter(|file| {
            if opts.skip_samples && is_sample_file(&file.name) {
                return false;
            }
            if include_subs && is_subtitle_file(&file.name) {
                return true;
            }
            matches_file_filter(&file.name, &opts.file_filter)
        })
        .map(|file| file.index as usize)
        .collect();
    if ids.is_empty() || ids.len() == files.len() {
        None
    } else {
        Some(ids)
    }
}

fn torrent_needs_file_filter(opts: &TorrentDownloadOptions) -> bool {
    opts.skip_samples || !opts.file_filter.eq_ignore_ascii_case("all")
}

fn is_initializing_only_files_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("initializing") || lower.contains("not resolved")
}

pub(super) async fn wait_and_update_only_files(
    api: &Api,
    id: u32,
    only_files: &HashSet<usize>,
) -> Result<(), String> {
    if let Ok(handle) = api.mgr_handle(torrent_id(id)) {
        let _ = handle.wait_until_initialized().await;
    }
    let mut last_err = None;
    for _ in 0..80 {
        match api
            .api_torrent_action_update_only_files(torrent_id(id), only_files)
            .await
        {
            Ok(_) => {
                if let Ok(item) = reload_torrent_item(api, id) {
                    hide_extra_files(&item);
                }
                return Ok(());
            }
            Err(err) => {
                let msg = err.to_string();
                if !is_initializing_only_files_error(&msg) {
                    return Err(msg);
                }
                last_err = Some(msg);
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
    }
    Err(last_err.unwrap_or_else(|| {
        tr!(
            "El torrent sigue preparando los archivos. Prueba otra vez en un momento.",
            "The torrent is still preparing its files. Try again in a moment."
        )
    }))
}
