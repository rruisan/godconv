//! Qué hay en disco de una descarga completa (vídeos, comprimidos…).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::archives;
use crate::downloads::completion::{file_looks_complete, item_is_finished};
use crate::downloads::files::{is_sample_file, scan_output_files};
use crate::downloads::model::DownloadItem;
use crate::probe;
use crate::tracks;

pub(super) fn video_paths_for(item: &DownloadItem) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut videos = Vec::new();
    for file in &item.files {
        if !file.included && !item_is_finished(item) {
            continue;
        }
        if !file_looks_complete(item, file) {
            continue;
        }
        let path = tracks::torrent_file_path(&item.output_dir, &file.name);
        if path.is_file() && probe::is_video_path(&path) && seen.insert(path.clone()) {
            videos.push(path);
        }
    }
    for path in scan_output_files(Path::new(&item.output_dir)) {
        if probe::is_video_path(&path)
            && !is_sample_file(&path.to_string_lossy())
            && seen.insert(path.clone())
        {
            videos.push(path);
        }
    }
    videos
}

fn completed_download_files(item: &DownloadItem) -> Vec<(PathBuf, Option<u64>)> {
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    for file in &item.files {
        if !file.included && !item_is_finished(item) {
            continue;
        }
        if !file_looks_complete(item, file) {
            continue;
        }
        let path = if Path::new(&file.name).is_absolute() {
            PathBuf::from(&file.name)
        } else {
            tracks::torrent_file_path(&item.output_dir, &file.name)
        };
        if path.is_file() && seen.insert(path.clone()) {
            let expected = if file.length > 0 {
                Some(file.length)
            } else {
                None
            };
            files.push((path, expected));
        }
    }
    // Solo los torrents tienen carpeta propia. La de una descarga web es la carpeta general de
    // descargas: recorrerla metía en el lote comprimidos ajenos (de otros torrents, incluso a
    // medio bajar, o del usuario) que luego se descomprimían y se borraban.
    if item.kind == "torrent" && item_is_finished(item) {
        for path in scan_output_files(Path::new(&item.output_dir)) {
            if seen.insert(path.clone()) {
                files.push((path, None));
            }
        }
    }
    files
}

/// Lo que hay en disco de un elemento completo, leído antes de tomar el candado del hub.
pub(super) struct CompletedScan {
    pub(super) files: Vec<(PathBuf, Option<u64>)>,
    /// Solo se calcula si hay algún comprimido; si no, no se consulta.
    pub(super) has_video: bool,
}

/// Recorre el disco en un hilo aparte: con el disco ocupado puede tardar, y mientras el hub
/// está bloqueado no avanza nada más (ni el cierre de las extracciones).
pub(super) async fn scan_completed(items: Vec<DownloadItem>) -> Vec<CompletedScan> {
    if items.is_empty() {
        return Vec::new();
    }
    tokio::task::spawn_blocking(move || {
        items
            .iter()
            .map(|item| {
                let files = completed_download_files(item);
                let has_archive = files
                    .iter()
                    .any(|(path, _)| archives::is_archive_path(path));
                let has_video = has_archive
                    && if item.kind == "torrent" {
                        output_has_video(Path::new(&item.output_dir))
                    } else {
                        files.iter().any(|(path, _)| probe::is_video_path(path))
                    };
                CompletedScan { files, has_video }
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}

fn output_has_video(dir: &Path) -> bool {
    scan_output_files(dir)
        .iter()
        .any(|path| probe::is_video_path(path) && !is_sample_file(&path.to_string_lossy()))
}

#[cfg(test)]
mod tests {
    use crate::downloads::model::{DownloadFile, DownloadItem};

    fn item(kind: &str, dir: &std::path::Path, file: &str) -> DownloadItem {
        DownloadItem {
            id: format!("{kind}:1"),
            kind: kind.into(),
            engine_id: 1,
            name: "x".into(),
            info_hash: if kind == "torrent" {
                "abc".into()
            } else {
                String::new()
            },
            source: "x".into(),
            status: "done".into(),
            percent: 100.0,
            downloaded_bytes: 4,
            total_bytes: 4,
            uploaded_bytes: 0,
            down_speed: 0,
            up_speed: 0,
            eta_secs: None,
            error: None,
            output_dir: dir.to_string_lossy().into_owned(),
            files: vec![DownloadFile {
                index: 0,
                name: file.into(),
                length: 4,
                included: true,
                downloaded: 4,
            }],
            peers_live: 0,
            peers_connecting: 0,
            peers_seen: 0,
            media_options: None,
            extract_audio: "original".into(),
            extract_subtitles: "original".into(),
            extract_audio_quality: "alta".into(),
            extract_status: None,
            extract_error: None,
            extracted_files: Vec::new(),
            extract_stage: None,
            extract_video: None,
            extract_videos: None,
            extract_step_percent: None,
            extract_notes: Vec::new(),
            extract_ocr_offer: Vec::new(),
            extract_ocr_suggest: Vec::new(),
            integrity: None,
        }
    }

    #[test]
    fn web_download_ignores_other_archives_in_shared_folder() {
        let dir = std::env::temp_dir().join(format!("godconv-scan-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("Otro torrent")).unwrap();
        std::fs::write(dir.join("video.mp4"), b"data").unwrap();
        std::fs::write(dir.join("Otro torrent").join("pack.zip"), b"data").unwrap();
        std::fs::write(dir.join("mio.zip"), b"data").unwrap();

        let web = super::completed_download_files(&item("media", &dir, "video.mp4"));
        let names: Vec<_> = web
            .iter()
            .map(|(p, _)| p.file_name().unwrap().to_owned())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("video.mp4")]);

        // Un torrent sí mira toda su carpeta (es solo suya).
        let torrent = super::completed_download_files(&item("torrent", &dir, "video.mp4"));
        assert_eq!(torrent.len(), 3);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
