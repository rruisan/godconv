//! Lo que hay en la carpeta de un torrent además de sus archivos elegidos.

use std::path::Path;

use librqbit::api::{Api, ApiTorrentListOpts};

use crate::downloads::files::{paths_equal, prune_empty_dirs};
use crate::downloads::model::DownloadItem;
use crate::downloads::torrent::mapping::map_item;
use crate::downloads::torrent::queries::fill_torrent_files;
use crate::downloads::torrent::selective_storage;

pub(super) fn hide_extra_files(item: &DownloadItem) {
    if item.files.is_empty() || item.output_dir.trim().is_empty() {
        return;
    }
    let files: Vec<_> = item
        .files
        .iter()
        .map(|file| selective_storage::LayoutFile {
            index: file.index,
            name: &file.name,
            included: file.included,
        })
        .collect();
    selective_storage::reconcile(std::path::Path::new(&item.output_dir), &files);
}

pub(crate) fn hide_loaded_torrents(api: &Api) {
    let torrents = api
        .api_torrent_list_ext(ApiTorrentListOpts { with_stats: false })
        .torrents;
    for details in torrents {
        let mut item = map_item(details);
        fill_torrent_files(api, &mut item);
        hide_extra_files(&item);
    }
}

pub(super) fn remove_app_leftovers(output_dir: &Path, download_dir: &Path, extracted: &[String]) {
    if output_dir.as_os_str().is_empty() || !output_dir.is_dir() {
        return;
    }
    for file in extracted {
        let path = Path::new(file);
        if path.starts_with(output_dir) {
            let _ = std::fs::remove_file(path);
            // La carpeta por vídeo que creó la extracción, si ya no tiene nada.
            if let Some(parent) = path.parent().filter(|p| *p != output_dir) {
                let _ = std::fs::remove_dir(parent);
            }
        }
    }
    // Una carpeta compartida (la de descargas) puede tener `.godconv` y huecos de otros torrents.
    let shared = paths_equal(output_dir, download_dir);
    if shared {
        return;
    }
    let _ = std::fs::remove_dir_all(output_dir.join(selective_storage::SPILL_DIR));
    prune_empty_dirs(output_dir);
}
