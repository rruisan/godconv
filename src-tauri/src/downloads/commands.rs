use std::path::PathBuf;
use std::time::Duration;

use librqbit::api::ApiTorrentListOpts;
use tauri::{AppHandle, State};

use crate::app::AppState;
use crate::downloads::completion::{scan_missing, track_completion};
use crate::downloads::config::{
    auto_verify_label, parse_auto_verify, resolve_output_folder, save_auto_verify,
    save_download_dir,
};
use crate::downloads::media;
use crate::downloads::model::{
    DownloadAddRequest, DownloadItem, DownloadSessionInfo, DownloadsSnapshot,
};
use crate::downloads::postprocess::extract::{defer_extract_until_complete, kick_pending_extracts};
use crate::downloads::postprocess::ocr_gate::resume_extracts;
use crate::downloads::postprocess::records::apply_extract;
use crate::downloads::postprocess::unpack::kick_archive_jobs_if_due;
use crate::downloads::postprocess::verify::{
    apply_integrity, cancel_verify, kick_verifications, request_verify,
};
use crate::downloads::torrent::add::torrent_add_inner;
use crate::downloads::torrent::mapping::{map_item, mbps_to_bps};
use crate::downloads::torrent::queries::fill_torrent_files;
use crate::downloads::torrent::session::{require_api, torrent_id};
use crate::downloads::torrent::source::looks_like_torrent_source;
use crate::downloads::torrent::stream::prefetch_container_header;
use crate::probe;

#[tauri::command]
pub async fn downloads_snapshot(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<DownloadsSnapshot, String> {
    let started = std::time::Instant::now();
    let (download_dir, error, api, auto_verify) = {
        let hub = state.downloads.lock().await;
        (
            hub.download_dir.to_string_lossy().into_owned(),
            hub.init_error.clone(),
            hub.api.clone(),
            auto_verify_label(hub.auto_verify).to_string(),
        )
    };

    let (mut media_items, media_speed) = media::snapshot_items(&state).await;
    let t_media = started.elapsed();
    let ready = !download_dir.trim().is_empty();

    let Some(api) = api else {
        kick_archive_jobs_if_due(&app, &media_items).await;
        kick_verifications(&app, &media_items).await;
        {
            let hub = state.downloads.lock().await;
            for item in &mut media_items {
                apply_integrity(item, &hub);
            }
        }
        return Ok(DownloadsSnapshot {
            session: DownloadSessionInfo {
                ready,
                error,
                download_dir,
                auto_verify,
                down_speed: media_speed,
                up_speed: 0,
                torrent_count: 0,
            },
            items: media_items,
        });
    };

    let mut items = api
        .api_torrent_list_ext(ApiTorrentListOpts { with_stats: true })
        .torrents
        .into_iter()
        .map(map_item)
        .collect::<Vec<_>>();
    for item in &mut items {
        fill_torrent_files(&api, item);
    }
    let t_list = started.elapsed();
    let mut to_pause = Vec::new();
    let mut missing = scan_missing(&state, &items).await;
    let t_missing = started.elapsed();
    let (extracts, staged) = {
        let mut hub = state.downloads.lock().await;
        for item in &mut items {
            let missing = missing.remove(&item.info_hash);
            if track_completion(&mut hub, item, missing) {
                to_pause.push(item.engine_id);
            }
            defer_extract_until_complete(&mut hub, item);
        }
        (hub.extracts.clone(), hub.staged.clone())
    };
    for id in to_pause {
        let _ = api.api_torrent_action_pause(torrent_id(id)).await;
    }
    items.retain(|item| !staged.contains(&item.engine_id));
    for item in &mut items {
        apply_extract(item, &extracts);
    }
    let torrent_count = items.len() as u32;
    items.append(&mut media_items);
    let t_pre = started.elapsed();
    kick_archive_jobs_if_due(&app, &items).await;
    let t_archive = started.elapsed();
    // Antes que las extracciones: una descarga recién completa debe quedar en cola de
    // comprobación para que la extracción espere a sus piezas.
    kick_verifications(&app, &items).await;
    kick_pending_extracts(&app, &items).await;
    let t_extract = started.elapsed();
    {
        let hub = state.downloads.lock().await;
        for item in &mut items {
            apply_integrity(item, &hub);
        }
    }
    let stats = api.api_session_stats();
    // La interfaz pide esto cada segundo: si tarda más, se retrasa lo que ve el usuario.
    let took = started.elapsed();
    if took > Duration::from_secs(1) {
        eprintln!(
            "[godconv] downloads_snapshot tardó {:.1} s con {} elementos              (media {:.2}, lista {:.2}, faltantes {:.2}, hub {:.2}, comprimidos {:.2}, extracciones {:.2})",
            took.as_secs_f32(),
            items.len(),
            t_media.as_secs_f32(),
            (t_list - t_media).as_secs_f32(),
            (t_missing - t_list).as_secs_f32(),
            (t_pre - t_missing).as_secs_f32(),
            (t_archive - t_pre).as_secs_f32(),
            (t_extract - t_archive).as_secs_f32(),
        );
    }
    Ok(DownloadsSnapshot {
        session: DownloadSessionInfo {
            ready,
            error: None,
            download_dir,
            auto_verify,
            down_speed: mbps_to_bps(stats.download_speed.mbps).saturating_add(media_speed),
            up_speed: mbps_to_bps(stats.upload_speed.mbps),
            torrent_count,
        },
        items,
    })
}

#[tauri::command]
pub async fn downloads_set_dir(
    app: AppHandle,
    state: State<'_, AppState>,
    dir: String,
) -> Result<String, String> {
    let path = PathBuf::from(dir.trim());
    if path.as_os_str().is_empty() {
        return Err(tr!(
            "Elige una carpeta de descargas.",
            "Choose a downloads folder."
        ));
    }
    std::fs::create_dir_all(&path).map_err(|e| {
        tr!(
            "No se pudo crear la carpeta: {e}",
            "Couldn't create the folder: {e}"
        )
    })?;
    save_download_dir(&app, &path)?;
    let mut hub = state.downloads.lock().await;
    hub.download_dir = path.clone();
    Ok(path.to_string_lossy().into_owned())
}

/// Nivel de la comprobación al terminar cada descarga: `off`, `quick`, `standard` o `thorough`.
#[tauri::command]
pub async fn downloads_set_auto_verify(
    app: AppHandle,
    state: State<'_, AppState>,
    level: String,
) -> Result<String, String> {
    let level = parse_auto_verify(&level);
    save_auto_verify(&app, level)?;
    state.downloads.lock().await.auto_verify = level;
    tracing::info!(
        nivel = auto_verify_label(level),
        "comprobación automática cambiada"
    );
    Ok(auto_verify_label(level).to_string())
}

#[tauri::command]
pub async fn downloads_add(
    app: AppHandle,
    state: State<'_, AppState>,
    req: DownloadAddRequest,
) -> Result<DownloadItem, String> {
    let output_folder = resolve_output_folder(&state, req.output_dir.as_deref()).await;
    let kind = req
        .kind
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match kind.as_str() {
        "media" => {
            if looks_like_torrent_source(&req.source) {
                return Err(tr!(
                    "Eso parece un torrent. Cambia a la pestaña Torrent.",
                    "That looks like a torrent. Switch to the Torrent tab."
                ));
            }
            media::add(
                app,
                &state,
                req.source,
                output_folder,
                req.media.unwrap_or_default(),
            )
            .await
        }
        "torrent" => {
            if media::is_media_url(&req.source) && !looks_like_torrent_source(&req.source) {
                return Err(tr!(
                    "Esa URL es de vídeo. Cambia a la pestaña YouTube y webs.",
                    "That's a video URL. Switch to the YouTube & websites tab."
                ));
            }
            torrent_add_inner(
                &state,
                req.source,
                output_folder,
                req.torrent.unwrap_or_default(),
            )
            .await
        }
        _ => {
            if media::is_media_url(&req.source) {
                media::add(
                    app,
                    &state,
                    req.source,
                    output_folder,
                    req.media.unwrap_or_default(),
                )
                .await
            } else {
                torrent_add_inner(
                    &state,
                    req.source,
                    output_folder,
                    req.torrent.unwrap_or_default(),
                )
                .await
            }
        }
    }
}

#[tauri::command]
pub async fn download_file_tracks(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: String,
    engine_id: u32,
    file_index: u32,
    path: String,
) -> Result<Vec<probe::MediaStreamInfo>, String> {
    if kind == "torrent" && !probe::container_header_ready(&path) {
        let api = require_api(&state).await?;
        prefetch_container_header(&api, engine_id, file_index, &path).await?;
    }
    probe::probe_media_streams(app, path).await.map_err(|err| {
        if err.contains("EBML") || err.contains("Invalid data") {
            tr!(
                "El inicio del archivo todavía no basta para leer las pistas de dentro.",
                "Not enough of the start of the file yet to read the tracks inside."
            )
        } else {
            err
        }
    })
}

/// El usuario no quiere esos paquetes: se recuerda y la extracción sigue sin ellos.
#[tauri::command]
pub async fn downloads_ocr_decline(
    app: AppHandle,
    state: State<'_, AppState>,
    capabilities: Vec<String>,
) -> Result<(), String> {
    {
        let mut hub = state.downloads.lock().await;
        hub.ocr_declined.extend(capabilities);
        hub.save_ocr_declined();
        hub.release_ocr_waits();
    }
    resume_extracts(&app).await;
    Ok(())
}

/// Comprueba (o vuelve a comprobar) una descarga: piezas del torrent y archivos.
/// `depth`: `quick`, `standard` o `thorough`.
#[tauri::command]
pub async fn downloads_verify(
    state: State<'_, AppState>,
    key: String,
    depth: Option<String>,
) -> Result<(), String> {
    let depth = crate::integrity::Depth::parse(depth.as_deref().unwrap_or("standard"));
    tracing::info!(key = %key, ?depth, "comprobación de integridad pedida");
    request_verify(&state, key.trim(), depth).await
}

#[tauri::command]
pub async fn downloads_verify_cancel(
    state: State<'_, AppState>,
    key: String,
) -> Result<(), String> {
    cancel_verify(&state, key.trim()).await
}
