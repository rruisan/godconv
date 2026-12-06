use std::collections::HashSet;
use std::path::{Path, PathBuf};

use librqbit::api::ApiTorrentListOpts;
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

use crate::app::AppState;
use crate::downloads::completion::{download_fully_complete, missing_names, torrent_disk_path};
use crate::downloads::config::resolve_output_folder;
use crate::downloads::files::collect_files;
use crate::downloads::media;
use crate::downloads::model::{
    DownloadAddRequest, DownloadItem, LocateResult, TorrentCommitRequest, TorrentPrepareRequest,
    TorrentPrepareStatus,
};
use crate::downloads::postprocess::extract::{kick_pending_extracts, stop_extract};
use crate::downloads::postprocess::records::apply_extract;
use crate::downloads::postprocess::unpack::kick_archive_jobs;
use crate::downloads::postprocess::verify::stop_verify;
use crate::downloads::torrent::add::{
    adopt_selected_files, stage_torrent_add, start_if_needed, torrent_add_inner, StageError,
};
use crate::downloads::torrent::layout::remove_app_leftovers;
use crate::downloads::torrent::mapping::map_item;
use crate::downloads::torrent::prepare::{
    discard_staged_torrent, finish_prepare, list_torrent_files, prepare_status, prepare_still_uses,
    TorrentPrepare,
};
use crate::downloads::torrent::queries::{fill_torrent_files, info_hash_of, reload_torrent_item};
use crate::downloads::torrent::selection::wait_and_update_only_files;
use crate::downloads::torrent::session::{require_api, torrent_id};
use crate::downloads::torrent::source::{
    guess_torrent_title, looks_like_torrent_source, parse_add_source,
};
use crate::shared::paths;
use crate::tracks;

fn preview_gone() -> String {
    tr!(
        "Esa vista previa ya no está.",
        "That preview is no longer available."
    )
}

fn torrent_not_found() -> String {
    tr!("No encuentro ese torrent.", "Can't find that torrent.")
}

fn video_url_here() -> String {
    tr!(
        "Esa URL es de vídeo. Usa la pestaña YouTube y webs.",
        "That's a video URL. Use the YouTube & websites tab."
    )
}

#[tauri::command]
pub async fn torrent_prepare(
    app: AppHandle,
    state: State<'_, AppState>,
    req: TorrentPrepareRequest,
) -> Result<TorrentPrepareStatus, String> {
    let source = req.source.trim().to_string();
    if source.is_empty() {
        return Err(tr!(
            "Pega un magnet, un enlace .torrent o elige un archivo.",
            "Paste a magnet, a .torrent link or choose a file."
        ));
    }
    if media::is_media_url(&source) && !looks_like_torrent_source(&source) {
        return Err(video_url_here());
    }
    parse_add_source(&source)?;
    let base = resolve_output_folder(&state, req.output_dir.as_deref()).await;
    let title = req
        .sub_folder
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| guess_torrent_title(&source));
    let folder = paths::titled_dir(Path::new(&base), &title);
    let folder_str = folder.to_string_lossy().into_owned();
    let token = Uuid::new_v4().to_string();
    {
        let mut hub = state.downloads.lock().await;
        hub.prepares.insert(
            token.clone(),
            TorrentPrepare {
                cancelled: false,
                engine_id: None,
                item: None,
                error: None,
                output_dir: folder_str.clone(),
                source: source.clone(),
            },
        );
    }

    let token_task = token.clone();
    let app_task = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app_task.state::<AppState>();
        let result = async {
            let api = require_api(&state).await?;
            list_torrent_files(&api, &source, &folder_str).await
        }
        .await;
        finish_prepare(&state, &token_task, result).await;
    });

    Ok(TorrentPrepareStatus {
        token,
        phase: "resolving".into(),
        error: None,
        item: None,
    })
}

#[tauri::command]
pub async fn torrent_prepare_status(
    state: State<'_, AppState>,
    token: String,
) -> Result<TorrentPrepareStatus, String> {
    let hub = state.downloads.lock().await;
    let job = hub.prepares.get(&token).ok_or_else(preview_gone)?;
    Ok(prepare_status(&token, job))
}

#[tauri::command]
pub async fn torrent_prepare_cancel(
    state: State<'_, AppState>,
    token: String,
) -> Result<(), String> {
    let (engine_id, output_dir, settled) = {
        let mut hub = state.downloads.lock().await;
        let Some(job) = hub.prepares.get_mut(&token) else {
            return Ok(());
        };
        job.cancelled = true;
        let settled = job.error.is_some() || job.item.is_some() || job.engine_id.is_some();
        job.item = None;
        let engine_id = job.engine_id.take();
        let output_dir = job.output_dir.clone();
        (engine_id, output_dir, settled)
    };
    if settled {
        let mut hub = state.downloads.lock().await;
        if let Some(id) = engine_id {
            hub.staged.remove(&id);
        }
        hub.prepares.remove(&token);
    }
    if let Some(id) = engine_id {
        if !prepare_still_uses(&state, id).await {
            discard_staged_torrent(&state, id, &output_dir).await;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn torrent_commit(
    state: State<'_, AppState>,
    req: TorrentCommitRequest,
) -> Result<DownloadItem, String> {
    if req.only_files.is_empty() {
        return Err(tr!(
            "Marca al menos un archivo.",
            "Select at least one file."
        ));
    }
    let output_dir = req.output_dir.trim().to_string();
    if output_dir.is_empty() {
        return Err(tr!(
            "Elige una carpeta de destino.",
            "Choose a destination folder."
        ));
    }
    let (source, info_hash) = {
        let hub = state.downloads.lock().await;
        let job = hub.prepares.get(&req.token).ok_or_else(preview_gone)?;
        if job.error.is_some() {
            return Err(job.error.clone().unwrap_or_else(|| {
                tr!("No se pudo leer el torrent.", "Couldn't read the torrent.")
            }));
        }
        if job.item.is_none() {
            return Err(tr!(
                "Sigo obteniendo los metadatos. Espera un momento.",
                "Still fetching the metadata. Wait a moment."
            ));
        }
        let info_hash = job.item.as_ref().map(|item| item.info_hash.clone());
        (job.source.clone(), info_hash)
    };

    let only: Vec<usize> = req.only_files.into_iter().map(|id| id as usize).collect();
    // La vista previa solo lee metadatos. El torrent se crea aquí, ya con la
    // selección, para no dejar en disco el resto de la carpeta.
    let item = match stage_torrent_add(
        &state,
        &source,
        output_dir.clone(),
        Some(only.clone()),
        req.start,
    )
    .await
    {
        Ok(mut item) => {
            if req.start {
                let api = require_api(&state).await?;
                start_if_needed(&api, item.engine_id).await?;
                item = reload_torrent_item(&api, item.engine_id).unwrap_or(item);
            }
            item
        }
        Err(StageError::AlreadyQueued) => {
            adopt_selected_files(
                &state,
                &source,
                &output_dir,
                &only,
                info_hash.as_deref(),
                req.start,
            )
            .await?
        }
        Err(err) => return Err(err.into()),
    };

    let mut hub = state.downloads.lock().await;
    hub.staged.remove(&item.engine_id);
    hub.prepares.remove(&req.token);
    if tracks::wants_mode(&req.extract_audio) || tracks::wants_mode(&req.extract_subtitles) {
        hub.remember_extract(
            &item.info_hash,
            &req.extract_audio,
            &req.extract_subtitles,
            &req.extract_audio_quality,
        );
    }
    let extracts = hub.extracts.clone();
    drop(hub);
    let mut item = item;
    apply_extract(&mut item, &extracts);
    Ok(item)
}

#[tauri::command]
pub async fn torrent_add(
    state: State<'_, AppState>,
    req: DownloadAddRequest,
) -> Result<DownloadItem, String> {
    tracing::info!(source = %req.source, "añadiendo torrent");
    if media::is_media_url(&req.source) && !looks_like_torrent_source(&req.source) {
        return Err(video_url_here());
    }
    let output_folder = resolve_output_folder(&state, req.output_dir.as_deref()).await;
    torrent_add_inner(
        &state,
        req.source,
        output_folder,
        req.torrent.unwrap_or_default(),
    )
    .await
}

#[tauri::command]
pub async fn torrent_pause(state: State<'_, AppState>, id: u32) -> Result<(), String> {
    tracing::info!(id, "torrent en pausa");
    let api = require_api(&state).await?;
    api.api_torrent_action_pause(torrent_id(id))
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn torrent_start(state: State<'_, AppState>, id: u32) -> Result<(), String> {
    tracing::info!(id, "torrent reanudado");
    let api = require_api(&state).await?;
    // Reanudar un torrent al que le faltan archivos es pedir que se vuelvan a bajar.
    if let Some(hash) = info_hash_of(&api, id) {
        let mut hub = state.downloads.lock().await;
        if hub
            .completed
            .get(&hash)
            .is_some_and(|rec| !rec.missing.is_empty())
        {
            hub.completed.remove(&hash);
            hub.missing_paused.remove(&hash);
            hub.save_completed();
        }
    }
    api.api_torrent_action_start(torrent_id(id))
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn torrent_forget(state: State<'_, AppState>, id: u32) -> Result<(), String> {
    tracing::info!(id, "torrent quitado de la lista");
    let api = require_api(&state).await?;
    let hash = info_hash_of(&api, id);
    stop_extract(&state, hash.as_deref()).await;
    stop_verify(&state, hash.as_deref()).await;
    api.api_torrent_action_forget(torrent_id(id))
        .await
        .map_err(|e| e.to_string())?;
    if let Some(hash) = hash {
        let mut hub = state.downloads.lock().await;
        hub.forget_extract(&hash);
        hub.forget_integrity(&hash.to_ascii_lowercase());
        hub.missing_paused.remove(&hash);
        if hub.completed.remove(&hash).is_some() {
            hub.save_completed();
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn torrent_delete(state: State<'_, AppState>, id: u32) -> Result<(), String> {
    tracing::info!(id, "torrent borrado del disco");
    let api = require_api(&state).await?;
    let hash = info_hash_of(&api, id);
    let output_dir = reload_torrent_item(&api, id)
        .map(|item| item.output_dir)
        .unwrap_or_default();
    stop_extract(&state, hash.as_deref()).await;
    stop_verify(&state, hash.as_deref()).await;
    api.api_torrent_action_delete(torrent_id(id))
        .await
        .map_err(|e| e.to_string())?;
    let mut extracted = Vec::new();
    let download_dir;
    {
        let mut hub = state.downloads.lock().await;
        download_dir = hub.download_dir.clone();
        if let Some(hash) = hash {
            if let Some(rec) = hub.extracts.get(&hash) {
                extracted = rec.extracted_files.clone();
            }
            hub.forget_extract(&hash);
            hub.forget_integrity(&hash.to_ascii_lowercase());
            hub.missing_paused.remove(&hash);
            if hub.completed.remove(&hash).is_some() {
                hub.save_completed();
            }
        }
    }
    // El motor solo borra los archivos del torrent; lo que añade la app (pistas
    // extraídas y `.godconv`) se queda si no se limpia aquí.
    let _ = tokio::task::spawn_blocking(move || {
        remove_app_leftovers(Path::new(&output_dir), &download_dir, &extracted)
    })
    .await;
    Ok(())
}

/// Busca en `dir` los archivos que faltan (mismo nombre y tamaño) y los deja en su sitio.
#[tauri::command]
pub async fn torrent_locate_files(
    state: State<'_, AppState>,
    id: u32,
    dir: String,
) -> Result<LocateResult, String> {
    let api = require_api(&state).await?;
    let hash = info_hash_of(&api, id).ok_or_else(torrent_not_found)?;
    let (output_dir, wanted) = {
        let hub = state.downloads.lock().await;
        let rec = hub.completed.get(&hash).ok_or_else(|| {
            tr!(
                "A este torrent no le falta nada.",
                "This torrent isn't missing anything."
            )
        })?;
        let wanted: Vec<(String, u64)> = rec
            .files
            .iter()
            .filter(|(name, _)| rec.missing.contains(name))
            .cloned()
            .collect();
        (rec.output_dir.clone(), wanted)
    };
    let root = PathBuf::from(dir.trim());
    let moved = tokio::task::spawn_blocking(move || {
        let mut found: Vec<PathBuf> = Vec::new();
        collect_files(&root, 0, &mut found);
        let mut moved = 0u32;
        for (name, length) in &wanted {
            let target = torrent_disk_path(&output_dir, name);
            let base = target.file_name().map(|n| n.to_os_string());
            let hit = found.iter().find(|path| {
                path.file_name().map(|n| n.to_os_string()) == base
                    && std::fs::metadata(path).is_ok_and(|m| m.len() == *length)
            });
            let Some(hit) = hit else {
                continue;
            };
            if let Some(parent) = target.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let ok = std::fs::rename(hit, &target).is_ok()
                || (std::fs::copy(hit, &target).is_ok() && std::fs::remove_file(hit).is_ok());
            if ok {
                moved += 1;
            }
        }
        moved
    })
    .await
    .map_err(|e| e.to_string())?;
    let mut hub = state.downloads.lock().await;
    let missing = match hub.completed.get_mut(&hash) {
        Some(rec) => {
            rec.missing = missing_names(&rec.output_dir, &rec.files, |_| true);
            rec.missing.len() as u32
        }
        None => 0,
    };
    if missing == 0 {
        hub.missing_paused.remove(&hash);
    }
    hub.save_completed();
    Ok(LocateResult { moved, missing })
}

#[tauri::command]
pub async fn torrent_set_files(
    state: State<'_, AppState>,
    id: u32,
    only_files: Vec<u32>,
) -> Result<(), String> {
    let api = require_api(&state).await?;
    let set: HashSet<usize> = only_files.into_iter().map(|i| i as usize).collect();
    wait_and_update_only_files(&api, id, &set).await
}

#[tauri::command]
pub async fn torrent_extract_tracks(
    app: AppHandle,
    state: State<'_, AppState>,
    id: u32,
    extract_audio: String,
    extract_subtitles: String,
    extract_audio_quality: Option<String>,
) -> Result<DownloadItem, String> {
    if !tracks::wants_mode(&extract_audio) && !tracks::wants_mode(&extract_subtitles) {
        return Err(tr!(
            "Elige un formato de audio o de subtítulos.",
            "Choose an audio or subtitle format."
        ));
    }
    let api = require_api(&state).await?;
    let mut item = api
        .api_torrent_list_ext(ApiTorrentListOpts { with_stats: true })
        .torrents
        .into_iter()
        .find(|t| t.id.map(|i| i as u32) == Some(id))
        .map(map_item)
        .ok_or_else(torrent_not_found)?;
    {
        let mut hub = state.downloads.lock().await;
        // Lo pide el usuario: los comprimidos que fallaron antes se vuelven a intentar.
        let dir = Path::new(&item.output_dir);
        hub.unpack_failed
            .retain(|path| !Path::new(path).starts_with(dir));
        if !hub.remember_extract(
            &item.info_hash,
            &extract_audio,
            &extract_subtitles,
            extract_audio_quality.as_deref().unwrap_or("alta"),
        ) {
            return Err(tr!(
                "Ya se están sacando las pistas de esta descarga; espera a que termine.",
                "Tracks are already being extracted from this download; wait for it to finish."
            ));
        }
        apply_extract(&mut item, &hub.extracts);
    }
    fill_torrent_files(&api, &mut item);
    if !download_fully_complete(&item) {
        return Err(tr!(
            "Espera a que la descarga termine al 100% antes de extraer o descomprimir.",
            "Wait for the download to reach 100% before extracting or unpacking."
        ));
    }
    kick_archive_jobs(&app, std::slice::from_ref(&item)).await;
    kick_pending_extracts(&app, std::slice::from_ref(&item)).await;
    Ok(item)
}
