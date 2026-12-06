//! Cuándo una descarga está completa de verdad y qué archivos le faltan después.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::app::AppState;
use crate::downloads::hub::DownloadHub;
use crate::downloads::model::{DownloadFile, DownloadItem};
use crate::tracks;

/// Archivos de un torrent que se vio completo; sirve para notar si luego desaparecen.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct CompletedRecord {
    pub(super) output_dir: String,
    pub(super) files: Vec<(String, u64)>,
    #[serde(default)]
    pub(super) missing: Vec<String>,
}

pub(super) fn torrent_disk_path(output_dir: &str, name: &str) -> PathBuf {
    if Path::new(name).is_absolute() {
        PathBuf::from(name)
    } else {
        tracks::torrent_file_path(output_dir, name)
    }
}

pub(super) fn missing_names(
    output_dir: &str,
    files: &[(String, u64)],
    wanted: impl Fn(&str) -> bool,
) -> Vec<String> {
    files
        .iter()
        .filter(|(name, _)| wanted(name))
        .filter(|(name, _)| !torrent_disk_path(output_dir, name).is_file())
        .map(|(name, _)| name.clone())
        .collect()
}

/// Cada cuánto se vuelve a comprobar en disco que siguen los archivos de un torrent completo.
/// Mientras tanto `track_completion` conserva lo que se vio la última vez.
const MISSING_RESCAN: Duration = Duration::from_secs(5);

/// Archivos que faltan de cada torrent con registro. Se leen del disco en un hilo aparte y sin
/// el hub bloqueado: con el disco ocupado cada comprobación puede tardar, y todo lo demás
/// (incluido el cierre de las extracciones) espera a ese candado.
pub(super) async fn scan_missing(
    state: &AppState,
    items: &[DownloadItem],
) -> HashMap<String, Vec<String>> {
    let jobs: Vec<(String, String, Vec<(String, u64)>, HashSet<String>)> = {
        let mut hub = state.downloads.lock().await;
        let now = Instant::now();
        let mut due = Vec::new();
        for item in items {
            let fresh = hub
                .missing_scans
                .get(&item.info_hash)
                .is_some_and(|at| now.duration_since(*at) < MISSING_RESCAN);
            if !fresh {
                due.push(item);
            }
        }
        let jobs: Vec<(String, String, Vec<(String, u64)>, HashSet<String>)> = due
            .into_iter()
            .filter(|item| {
                item.kind == "torrent"
                    && !item.info_hash.is_empty()
                    && !item.output_dir.trim().is_empty()
            })
            .filter_map(|item| {
                let rec = hub.completed.get(&item.info_hash)?;
                let wanted = item
                    .files
                    .iter()
                    .filter(|f| f.included)
                    .map(|f| f.name.clone())
                    .collect();
                Some((
                    item.info_hash.clone(),
                    rec.output_dir.clone(),
                    rec.files.clone(),
                    wanted,
                ))
            })
            .collect();
        for (hash, ..) in &jobs {
            hub.missing_scans.insert(hash.clone(), now);
        }
        jobs
    };
    if jobs.is_empty() {
        return HashMap::new();
    }
    tokio::task::spawn_blocking(move || {
        jobs.into_iter()
            .map(|(hash, dir, files, wanted)| {
                let missing = missing_names(&dir, &files, |name| wanted.contains(name));
                (hash, missing)
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}

pub(super) fn load_completed(path: &Path) -> HashMap<String, CompletedRecord> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub(super) fn save_completed(path: &Path, map: &HashMap<String, CompletedRecord>) {
    if path.as_os_str().is_empty() {
        return;
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(map) {
        let _ = std::fs::write(path, json);
    }
}

impl DownloadHub {
    pub(super) fn save_completed(&self) {
        save_completed(&self.completed_path, &self.completed);
    }
}

pub(super) fn item_is_finished(item: &DownloadItem) -> bool {
    download_fully_complete(item)
}

pub(super) fn download_fully_complete(item: &DownloadItem) -> bool {
    if item.status != "done" && item.status != "seeding" {
        return false;
    }
    if item.percent < 99.5 {
        return false;
    }
    if item.total_bytes > 0 && item.downloaded_bytes.saturating_add(64 * 1024) < item.total_bytes {
        return false;
    }
    let selected = item.files.iter().filter(|file| file.included);
    let mut any = false;
    for file in selected {
        any = true;
        if file.length > 0 && file.downloaded < file.length {
            return false;
        }
    }
    any || item.total_bytes > 0
}

/// Apunta los torrents completos y marca como "missing" los que han perdido archivos.
/// Devuelve `true` si hay que pausarlo para que el motor no vuelva a bajar lo que falta.
///
/// `missing` son los archivos que faltan, ya comprobados en disco fuera del candado del hub
/// (ver `scan_missing`); `None` si ese torrent no tenía registro al comprobarlo.
pub(super) fn track_completion(
    hub: &mut DownloadHub,
    item: &mut DownloadItem,
    missing: Option<Vec<String>>,
) -> bool {
    if item.kind != "torrent" || item.info_hash.is_empty() || item.output_dir.trim().is_empty() {
        return false;
    }
    let hash = item.info_hash.clone();
    let complete = download_fully_complete(item);
    let mut changed = false;
    let mut flagged = false;
    if let Some(rec) = hub.completed.get_mut(&hash) {
        let missing = missing.unwrap_or_else(|| rec.missing.clone());
        if missing != rec.missing {
            rec.missing = missing;
            changed = true;
        }
        if rec.missing.is_empty() {
            if complete {
                let files = included_files(item);
                if rec.files != files || rec.output_dir != item.output_dir {
                    rec.files = files;
                    rec.output_dir = item.output_dir.clone();
                    changed = true;
                }
            }
        } else {
            flagged = true;
        }
    } else if complete {
        hub.completed.insert(
            hash.clone(),
            CompletedRecord {
                output_dir: item.output_dir.clone(),
                files: included_files(item),
                missing: Vec::new(),
            },
        );
        changed = true;
    }
    if changed {
        hub.save_completed();
    }
    if !flagged {
        hub.missing_paused.remove(&hash);
        return false;
    }
    let live = !matches!(item.status.as_str(), "paused" | "done" | "error");
    let missing = hub.completed[&hash].missing.clone();
    let shown: Vec<&str> = missing
        .iter()
        .map(|name| name.rsplit(['/', '\\']).next().unwrap_or(name))
        .take(3)
        .collect();
    let more = missing.len().saturating_sub(shown.len());
    let more = if more > 0 {
        tr!(" y {more} más", " and {more} more")
    } else {
        String::new()
    };
    item.error = Some(tr!(
        "Archivos no encontrados: {}{}. Devuélvelos a su carpeta o usa «Buscar archivos»; \
         «Reanudar» los volvería a descargar.",
        "Files not found: {}{}. Put them back in their folder or use “Find files”; \
         “Resume” would download them again.",
        shown.join(", "),
        more
    ));
    item.status = "missing".into();
    live && hub.missing_paused.insert(hash)
}

fn included_files(item: &DownloadItem) -> Vec<(String, u64)> {
    item.files
        .iter()
        .filter(|f| f.included)
        .map(|f| (f.name.clone(), f.length))
        .collect()
}

pub(super) fn file_looks_complete(item: &DownloadItem, file: &DownloadFile) -> bool {
    download_fully_complete(item) && (file.length == 0 || file.downloaded >= file.length)
}

#[cfg(test)]
mod tests {
    #[test]
    fn waits_for_full_download_before_post_actions() {
        let mut item = super::DownloadItem {
            id: "torrent:1".into(),
            kind: "torrent".into(),
            engine_id: 1,
            name: "x".into(),
            info_hash: "abc".into(),
            source: "abc".into(),
            status: "downloading".into(),
            percent: 27.0,
            downloaded_bytes: 2_000_000_000,
            total_bytes: 7_500_000_000,
            uploaded_bytes: 0,
            down_speed: 1,
            up_speed: 0,
            eta_secs: None,
            error: None,
            output_dir: "/tmp".into(),
            files: vec![super::DownloadFile {
                index: 0,
                name: "a.part1.rar".into(),
                length: 996_147_200,
                included: true,
                downloaded: 996_147_200,
            }],
            peers_live: 0,
            peers_connecting: 0,
            peers_seen: 0,
            media_options: None,
            extract_audio: "original".into(),
            extract_subtitles: "original".into(),
            extract_audio_quality: "alta".into(),
            extract_status: Some("error".into()),
            extract_error: Some("No hay vídeos".into()),
            extracted_files: Vec::new(),
            extract_stage: None,
            extract_video: None,
            extract_videos: None,
            extract_step_percent: None,
            extract_notes: Vec::new(),
            extract_ocr_offer: Vec::new(),
            extract_ocr_suggest: Vec::new(),
            integrity: None,
        };
        assert!(!super::download_fully_complete(&item));
        item.status = "seeding".into();
        item.percent = 100.0;
        item.downloaded_bytes = item.total_bytes;
        item.files[0].downloaded = item.files[0].length;
        assert!(super::download_fully_complete(&item));
    }
}
