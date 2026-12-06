//! Descompresión automática de los comprimidos de las descargas completas.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};

use crate::app::AppState;
use crate::archives;
use crate::downloads::completion::download_fully_complete;
use crate::downloads::hub::DownloadHub;
use crate::downloads::model::DownloadItem;
use crate::downloads::postprocess::extract::kick_pending_extracts;
use crate::downloads::postprocess::scan::scan_completed;

impl DownloadHub {
    pub(crate) fn load_unpacked(&mut self) {
        let Ok(raw) = std::fs::read_to_string(&self.unpacked_path) else {
            return;
        };
        if let Ok(list) = serde_json::from_str::<Vec<String>>(&raw) {
            self.unpacked = list.into_iter().collect();
        }
    }

    fn save_unpacked(&self) {
        if self.unpacked_path.as_os_str().is_empty() {
            return;
        }
        if let Some(parent) = self.unpacked_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut list: Vec<String> = self.unpacked.iter().cloned().collect();
        list.sort();
        if let Ok(json) = serde_json::to_string_pretty(&list) {
            let _ = std::fs::write(&self.unpacked_path, json);
        }
    }

    fn mark_unpacked(&mut self, path: &Path) {
        self.unpacked.insert(path.to_string_lossy().into_owned());
        self.save_unpacked();
    }

    pub(super) fn was_unpacked(&self, path: &Path) -> bool {
        self.unpacked.contains(&path.to_string_lossy().into_owned())
    }
}

/// Cada cuánto se vuelve a mirar en disco una descarga completa que no ha cambiado.
const ARCHIVE_RESCAN: Duration = Duration::from_secs(60);

/// Lo que, si cambia, obliga a volver a buscar comprimidos en una descarga.
fn archive_scan_key(item: &DownloadItem) -> String {
    // El id de un torrent se reutiliza al borrarlo y añadir otro; el hash no.
    format!(
        "{}|{}|{}|{}|{}",
        item.info_hash,
        item.status,
        item.total_bytes,
        item.files.len(),
        item.output_dir
    )
}

/// Versión para el refresco de cada segundo: recorrer el disco de todas las descargas completas
/// cada vez lo hacía tardar más de un segundo, así que solo se mira lo que cambió o lo que hace
/// `ARCHIVE_RESCAN` que no se mira.
pub(crate) async fn kick_archive_jobs_if_due(app: &AppHandle, items: &[DownloadItem]) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let due: Vec<DownloadItem> = {
        let mut hub = state.downloads.lock().await;
        let now = Instant::now();
        let mut due = Vec::new();
        for item in items.iter().filter(|item| download_fully_complete(item)) {
            let key = archive_scan_key(item);
            let fresh = hub
                .archive_scans
                .get(&item.id)
                .is_some_and(|(seen, at)| *seen == key && now.duration_since(*at) < ARCHIVE_RESCAN);
            if !fresh {
                hub.archive_scans.insert(item.id.clone(), (key, now));
                due.push(item.clone());
            }
        }
        due
    };
    kick_archive_jobs(app, &due).await;
}

pub(crate) async fn kick_archive_jobs(app: &AppHandle, items: &[DownloadItem]) {
    let mut jobs = Vec::new();
    let complete: Vec<DownloadItem> = items
        .iter()
        .filter(|item| download_fully_complete(item))
        .cloned()
        .collect();
    let scans = scan_completed(complete.clone()).await;
    if let Some(state) = app.try_state::<AppState>() {
        let mut hub = state.downloads.lock().await;
        for (item, scan) in complete.iter().zip(scans) {
            let dest = PathBuf::from(&item.output_dir);
            let remove_archive = item.kind != "torrent";
            for (path, expected) in scan.files {
                if !archives::is_archive_path(&path) {
                    continue;
                }
                let key = path.to_string_lossy().into_owned();
                if hub.unpacking.contains(&key) || hub.unpack_failed.contains(&key) {
                    continue;
                }
                if hub.was_unpacked(&path) && scan.has_video {
                    continue;
                }
                hub.unpacking.insert(key);
                jobs.push((item.clone(), path, dest.clone(), expected, remove_archive));
            }
        }
    }
    for (item, path, dest, expected, remove_archive) in jobs {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let path_for_key = path.clone();
            let info_hash = item.info_hash.clone();
            let outcome = tokio::task::spawn_blocking(move || {
                archives::unpack_completed(&path, &dest, expected, remove_archive)
            })
            .await;
            let unpack_err = match &outcome {
                Ok(Ok(_)) => None,
                Ok(Err(err)) => Some(err.clone()),
                Err(err) => Some(tr!(
                    "La descompresión se interrumpió: {err}",
                    "Unpacking was interrupted: {err}"
                )),
            };
            let retry = unpack_err
                .as_ref()
                .is_some_and(|err| archives::is_incomplete(err));
            let unpacked_ok = unpack_err.is_none();
            if let Some(state) = app.try_state::<AppState>() {
                let mut hub = state.downloads.lock().await;
                hub.unpacking
                    .remove(&path_for_key.to_string_lossy().into_owned());
                if unpacked_ok {
                    hub.mark_unpacked(&path_for_key);
                } else if retry {
                    // Que el próximo refresco lo vuelva a intentar sin esperar a `ARCHIVE_RESCAN`.
                    hub.archive_scans.remove(&item.id);
                } else {
                    hub.unpack_failed
                        .insert(path_for_key.to_string_lossy().into_owned());
                    if let Some(err) = unpack_err.clone() {
                        if let Some(rec) = hub.extracts.get_mut(&info_hash) {
                            rec.status = "error".into();
                            rec.error = Some(err);
                            hub.save_extracts();
                        }
                    }
                }
            }
            if unpacked_ok {
                kick_pending_extracts(&app, std::slice::from_ref(&item)).await;
            }
        });
    }
}
