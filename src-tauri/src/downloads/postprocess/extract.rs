//! Cola de extracción de pistas de los torrents completos.

use std::collections::HashSet;
use std::time::Duration;

use tauri::{AppHandle, Manager};

use crate::app::AppState;
use crate::archives;
use crate::downloads::completion::download_fully_complete;
use crate::downloads::hub::DownloadHub;
use crate::downloads::model::DownloadItem;
use crate::downloads::postprocess::ocr_gate::missing_ocr_packs;
use crate::downloads::postprocess::records::TorrentExtractRecord;
use crate::downloads::postprocess::scan::{scan_completed, video_paths_for};
use crate::ocr;
use crate::ocr::packs::OcrPackOffer;
use crate::tracks;

/// Corta la extracción y espera a que ffmpeg suelte el vídeo antes de borrarlo.
pub(crate) async fn stop_extract(state: &AppState, hash: Option<&str>) {
    let Some(hash) = hash else {
        return;
    };
    let control = state.downloads.lock().await.extract_control(hash);
    if let Some(control) = control {
        control.cancel();
        control.wait_idle(Duration::from_secs(5)).await;
    }
}

pub(crate) fn defer_extract_until_complete(hub: &mut DownloadHub, item: &DownloadItem) {
    if download_fully_complete(item) {
        return;
    }
    let Some(rec) = hub.extracts.get_mut(&item.info_hash) else {
        return;
    };
    if rec.status == "done" || rec.status == "extracting" {
        return;
    }
    if rec.status != "pending" || rec.error.is_some() {
        rec.status = "pending".into();
        rec.error = None;
        hub.save_extracts();
    }
}

pub(crate) async fn kick_pending_extracts(app: &AppHandle, items: &[DownloadItem]) {
    let mut to_start = Vec::new();
    if let Some(state) = app.try_state::<AppState>() {
        // Casi nunca hay nada pendiente: solo se mira el disco de los que sí.
        let candidates: Vec<DownloadItem> = {
            let hub = state.downloads.lock().await;
            items
                .iter()
                .filter(|item| item.kind == "torrent" && download_fully_complete(item))
                .filter(|item| !hub.verify_blocks_extract(&item.info_hash))
                .filter(|item| {
                    hub.extracts.get(&item.info_hash).is_some_and(|rec| {
                        rec.status == "pending"
                            && (tracks::wants_mode(&rec.extract_audio)
                                || tracks::wants_mode(&rec.extract_subtitles))
                    })
                })
                .cloned()
                .collect()
        };
        let scans = scan_completed(candidates.clone()).await;
        let mut hub = state.downloads.lock().await;
        for (item, scan) in candidates.iter().zip(scans) {
            let waiting_archives = scan.files.iter().any(|(path, _)| {
                archives::is_archive_path(path)
                    && (hub.unpacking.contains(&path.to_string_lossy().into_owned())
                        || (!hub.was_unpacked(path) && !scan.has_video))
            });
            if hub.verify_blocks_extract(&item.info_hash) {
                continue;
            }
            let Some(rec) = hub.extracts.get_mut(&item.info_hash) else {
                continue;
            };
            if rec.status != "pending"
                || (!tracks::wants_mode(&rec.extract_audio)
                    && !tracks::wants_mode(&rec.extract_subtitles))
            {
                continue;
            }
            if waiting_archives {
                continue;
            }
            let control = tracks::ExtractControl::default();
            control.set_stage(tr_str!("En cola", "Queued"));
            rec.status = "extracting".into();
            rec.error = None;
            rec.notes.clear();
            rec.control = Some(control.clone());
            to_start.push((item.clone(), rec.clone(), control));
        }
        if !to_start.is_empty() {
            hub.save_extracts();
        }
    }
    for (item, rec, control) in to_start {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            run_extract_job(app, item, rec, control).await;
        });
    }
}

/// Dos extracciones a la vez como máximo: el OCR usa todos los núcleos. Dentro de cada una,
/// las lecturas del vídeo se turnan por disco y CPU (ver `infra::throttle`).
static EXTRACT_SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

async fn run_extract_job(
    app: AppHandle,
    item: DownloadItem,
    rec: TorrentExtractRecord,
    control: tracks::ExtractControl,
) {
    control.set_stage(tr_str!("En cola", "Queued"));
    let _permit = EXTRACT_SLOT.acquire().await.ok();
    if control.is_cancelled() {
        return;
    }
    let _active = control.begin();
    control.set_stage(tr_str!("Empezando", "Starting"));
    let videos = video_paths_for(&item);
    let plan = tracks::ExtractPlan::new(
        &rec.extract_audio,
        &rec.extract_subtitles,
        &rec.extract_audio_quality,
    );
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };

    if !control.is_cancelled() && plan.wants_subs() && !plan.subs_original() && !videos.is_empty() {
        control.set_stage(tr_str!(
            "Comprobando el OCR de los subtítulos",
            "Checking subtitle OCR"
        ));
        let offers = missing_ocr_packs(&app, &videos).await;
        if !offers.is_empty() {
            let mut hub = state.downloads.lock().await;
            let skip: HashSet<String> = hub.ocr_declined.union(&hub.ocr_skip).cloned().collect();
            let offers: Vec<OcrPackOffer> = offers
                .into_iter()
                .filter(|offer| !skip.contains(&offer.capability))
                .collect();
            if !offers.is_empty() {
                if let Some(stored) = hub.extracts.get_mut(&item.info_hash) {
                    if stored.control.as_ref().is_some_and(|c| c.same(&control)) {
                        stored.control = None;
                        stored.status = "needs_ocr".into();
                        stored.ocr_offer = offers;
                        hub.save_extracts();
                    }
                }
                return;
            }
        }
    }

    let outcome = if control.is_cancelled() {
        tracks::ExtractOutcome {
            files: Vec::new(),
            notes: Vec::new(),
            ocr_langs: Vec::new(),
            error: None,
            cancelled: true,
        }
    } else if videos.is_empty() {
        tracks::ExtractOutcome {
            files: Vec::new(),
            notes: Vec::new(),
            ocr_langs: Vec::new(),
            error: Some(tr!(
                "No hay vídeos completos para extraer pistas.",
                "There are no complete videos to extract tracks from."
            )),
            cancelled: false,
        }
    } else {
        tracks::extract_tracks_from_videos(&app, &videos, &plan, &control).await
    };
    let suggest = if outcome.ocr_langs.is_empty() {
        Vec::new()
    } else {
        let installed = tauri::async_runtime::spawn_blocking(ocr::installed_languages)
            .await
            .unwrap_or_default();
        let langs: Vec<Option<String>> = outcome.ocr_langs.iter().cloned().map(Some).collect();
        ocr::packs::offers_for(&langs, &installed)
    };

    let mut hub = state.downloads.lock().await;
    let Some(stored) = hub.extracts.get_mut(&item.info_hash) else {
        return;
    };
    // Un trabajo más nuevo ya tomó el relevo: no pisar su estado.
    if !stored
        .control
        .as_ref()
        .is_some_and(|current| current.same(&control))
    {
        return;
    }
    stored.control = None;
    stored.ocr_offer.clear();
    stored.ocr_suggest = suggest;
    if outcome.cancelled {
        stored.status = "error".into();
        stored.error = Some(tr!("Extracción cancelada.", "Extraction cancelled."));
    } else {
        stored.extracted_files = outcome.files;
        stored.notes = outcome.notes;
        if stored.extracted_files.is_empty() {
            stored.status = "error".into();
            stored.error = outcome.error.or_else(|| {
                Some(if stored.notes.is_empty() {
                    tr!(
                        "No había pistas de audio o subtítulos para extraer.",
                        "There were no audio or subtitle tracks to extract."
                    )
                } else {
                    stored.notes.join(" ")
                })
            });
        } else {
            stored.status = "done".into();
            stored.error = outcome.error;
        }
    }
    hub.save_extracts();
}
