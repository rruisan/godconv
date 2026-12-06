//! Detalles del motor → `DownloadItem`.

use crate::downloads::model::{DownloadFile, DownloadItem};
use librqbit::api::TorrentDetailsResponse;
use librqbit::{TorrentStats, TorrentStatsState};

pub(crate) fn mbps_to_bps(mbps: f64) -> u64 {
    if !mbps.is_finite() || mbps <= 0.0 {
        0
    } else {
        (mbps * 1024.0 * 1024.0).round() as u64
    }
}

fn status_from_stats(stats: &TorrentStats) -> String {
    match stats.state {
        TorrentStatsState::Initializing { .. } => "checking".into(),
        TorrentStatsState::Error => "error".into(),
        TorrentStatsState::Paused => {
            if stats.finished {
                "done".into()
            } else {
                "paused".into()
            }
        }
        TorrentStatsState::Live => {
            if stats.finished {
                "seeding".into()
            } else {
                "downloading".into()
            }
        }
    }
}

pub(crate) fn map_item(details: TorrentDetailsResponse) -> DownloadItem {
    let engine_id = details.id.unwrap_or(0) as u32;
    let stats = details.stats;
    let (status, percent, downloaded, total, uploaded, down_speed, up_speed, eta_secs, error) =
        if let Some(stats) = stats.as_ref() {
            let down_speed = stats
                .live
                .as_ref()
                .map(|live| mbps_to_bps(live.download_speed.mbps))
                .unwrap_or(0);
            let up_speed = stats
                .live
                .as_ref()
                .map(|live| mbps_to_bps(live.upload_speed.mbps))
                .unwrap_or(0);
            let remaining = stats.total_bytes.saturating_sub(stats.progress_bytes);
            let eta_secs = if down_speed > 0 && remaining > 0 && !stats.finished {
                Some(remaining / down_speed)
            } else {
                None
            };
            let percent = if stats.total_bytes == 0 {
                if stats.finished {
                    100.0
                } else {
                    0.0
                }
            } else {
                (stats.progress_bytes as f64 / stats.total_bytes as f64 * 100.0).clamp(0.0, 100.0)
                    as f32
            };
            (
                status_from_stats(stats),
                percent,
                stats.progress_bytes,
                stats.total_bytes,
                stats.uploaded_bytes,
                down_speed,
                up_speed,
                eta_secs,
                stats.error.clone(),
            )
        } else {
            ("queued".into(), 0.0, 0, 0, 0, 0, 0, None, None)
        };

    let file_progress = stats
        .as_ref()
        .map(|s| s.file_progress.as_slice())
        .unwrap_or(&[]);
    let (peers_live, peers_connecting, peers_seen) = stats
        .as_ref()
        .and_then(|s| s.live.as_ref())
        .map(|live| {
            (
                live.snapshot.peer_stats.live,
                live.snapshot.peer_stats.connecting,
                live.snapshot.peer_stats.seen,
            )
        })
        .unwrap_or((0, 0, 0));

    let files = details
        .files
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .map(|(index, file)| DownloadFile {
            index: index as u32,
            name: file.name,
            length: file.length,
            included: file.included,
            downloaded: file_progress.get(index).copied().unwrap_or(0),
        })
        .collect::<Vec<_>>();

    let total_bytes = if total > 0 {
        total
    } else {
        files.iter().map(|f| f.length).sum()
    };

    DownloadItem {
        id: format!("torrent:{engine_id}"),
        kind: "torrent".into(),
        engine_id,
        name: details
            .name
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| details.info_hash.clone()),
        info_hash: details.info_hash.clone(),
        source: details.info_hash,
        status,
        percent,
        downloaded_bytes: downloaded,
        total_bytes,
        uploaded_bytes: uploaded,
        down_speed,
        up_speed,
        eta_secs,
        error,
        output_dir: details.output_folder,
        files,
        peers_live,
        peers_connecting,
        peers_seen,
        media_options: None,
        extract_audio: "none".into(),
        extract_subtitles: "none".into(),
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
