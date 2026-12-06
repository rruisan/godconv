//! Ciclo de vida de una descarga web: alta, cola, pausa, reanudación y borrado.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::app::AppState;
use crate::downloads::media::ai_subs::generate_missing;
use crate::downloads::media::hub::{MediaHandle, MediaJobState};
use crate::downloads::media::persist::persist;
use crate::downloads::media::recovery::{
    looks_like_file_lock_error, recover_locked_output, with_temp_component,
};
use crate::downloads::media::source::{display_name_from_url, normalize_media_url};
use crate::downloads::media::ytdlp::runner::{archive_path, download_with_ytdlp};
use crate::downloads::model::{DownloadItem, MediaDownloadOptions};
use crate::downloads::postprocess::unpack::kick_archive_jobs;
use tauri::{AppHandle, Manager};

pub async fn snapshot_items(state: &AppState) -> (Vec<DownloadItem>, u64) {
    let handles = {
        let hub = state.media.lock().await;
        let mut pairs = hub
            .jobs
            .iter()
            .map(|(id, handle)| (*id, handle.clone()))
            .collect::<Vec<_>>();
        pairs.sort_by_key(|(id, _)| *id);
        pairs.into_iter().map(|(_, h)| h).collect::<Vec<_>>()
    };
    let mut items = Vec::with_capacity(handles.len());
    let mut down_speed = 0u64;
    for handle in handles {
        let snap = handle.state.lock().await;
        down_speed = down_speed.saturating_add(snap.down_speed);
        items.push(snap.to_item());
    }
    (items, down_speed)
}

pub async fn add(
    app: AppHandle,
    state: &AppState,
    url: String,
    output_dir: String,
    options: MediaDownloadOptions,
) -> Result<DownloadItem, String> {
    let url = normalize_media_url(&url);
    if url.trim().is_empty() {
        return Err(tr!("Pega un enlace de vídeo.", "Paste a video link."));
    }
    std::fs::create_dir_all(&output_dir).map_err(|e| {
        tr!(
            "No se pudo crear la carpeta de salida: {e}",
            "Couldn't create the output folder: {e}"
        )
    })?;

    let handle = {
        let mut hub = state.media.lock().await;
        let id = hub.next_id;
        hub.next_id += 1;
        let handle = Arc::new(MediaHandle {
            cancelled: Arc::new(AtomicBool::new(false)),
            child: Arc::new(Mutex::new(None)),
            state: tokio::sync::Mutex::new(MediaJobState {
                id,
                url: url.clone(),
                name: display_name_from_url(&url),
                status: "queued".into(),
                percent: 0.0,
                downloaded_bytes: 0,
                total_bytes: 0,
                down_speed: 0,
                eta_secs: None,
                error: None,
                output_dir: output_dir.clone(),
                files: Vec::new(),
                options,
                stage: None,
                playlist_index: 0,
                playlist_count: 0,
                item: Default::default(),
            }),
        });
        hub.jobs.insert(id, handle.clone());
        handle
    };

    persist(&app, state).await;
    spawn_job(app, handle.clone());
    let item = handle.state.lock().await.to_item();
    tracing::info!(
        id = item.engine_id,
        url = %item.source,
        kind = item.media_options.as_ref().map(|o| o.kind.as_str()).unwrap_or(""),
        "descarga web en cola"
    );
    Ok(item)
}

fn spawn_job(app: AppHandle, handle: Arc<MediaHandle>) {
    tauri::async_runtime::spawn(async move {
        run_job(app, handle).await;
    });
}

async fn run_job(app: AppHandle, handle: Arc<MediaHandle>) {
    let gate = {
        let state = app.state::<AppState>();
        let hub = state.media.lock().await;
        hub.gate.clone()
    };

    {
        let mut snap = handle.state.lock().await;
        if handle.cancelled.load(Ordering::SeqCst) {
            snap.status = "paused".into();
            snap.down_speed = 0;
            return;
        }
        snap.status = "queued".into();
        snap.error = None;
        snap.down_speed = 0;
    }

    let _permit = gate.acquire().await;
    if handle.cancelled.load(Ordering::SeqCst) {
        let mut snap = handle.state.lock().await;
        snap.status = "paused".into();
        return;
    }

    {
        let mut snap = handle.state.lock().await;
        snap.status = "checking".into();
    }

    let mut ai_note = None;
    let downloaded = download_with_ytdlp(&app, &handle).await;
    // Aunque la descarga haya fallado a medias, lo ya bajado recibe sus subtítulos.
    let result = if handle.cancelled.load(Ordering::SeqCst) {
        downloaded.map(|_| ())
    } else {
        match (generate_missing(&app, &handle).await, downloaded) {
            (Err(err), _) => Err(err),
            (Ok(note), Ok(sponsor)) => {
                ai_note = join_notes(sponsor, note);
                Ok(())
            }
            (Ok(_), Err(err)) => Err(err),
        }
    };
    {
        let mut snap = handle.state.lock().await;
        snap.down_speed = 0;
        snap.eta_secs = None;
        snap.stage = None;
        match result {
            Ok(()) => {
                snap.status = "done".into();
                snap.percent = 100.0;
                snap.error = ai_note;
                if snap.total_bytes > 0 {
                    snap.downloaded_bytes = snap.total_bytes;
                }
            }
            Err(err) => {
                if handle.cancelled.load(Ordering::SeqCst) {
                    snap.status = "paused".into();
                    snap.error = None;
                } else {
                    snap.status = "error".into();
                    snap.error = Some(err);
                }
            }
        }
    }

    let item = handle.state.lock().await.to_item();
    match item.status.as_str() {
        "done" => tracing::info!(id = item.engine_id, name = %item.name, "descarga web terminada"),
        "error" => tracing::error!(
            id = item.engine_id,
            name = %item.name,
            error = item.error.as_deref().unwrap_or(""),
            "descarga web fallida"
        ),
        "paused" => tracing::info!(id = item.engine_id, name = %item.name, "descarga web pausada"),
        other => tracing::info!(id = item.engine_id, status = other, "descarga web cerrada"),
    }
    if item.status == "done" {
        kick_archive_jobs(&app, std::slice::from_ref(&item)).await;
    }

    if let Some(state) = app.try_state::<AppState>() {
        persist(&app, &*state).await;
    }
}

pub(super) fn kill_job(handle: &MediaHandle) {
    if let Ok(mut guard) = handle.child.lock() {
        if let Some(child) = guard.take() {
            let pid = child.pid();
            let _ = child.kill();
            #[cfg(windows)]
            {
                let _ = std::process::Command::new("taskkill")
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
            }
            #[cfg(not(windows))]
            let _ = pid;
        }
    }
}

pub async fn pause(app: &AppHandle, state: &AppState, id: u32) -> Result<(), String> {
    let handle = require_job(state, id).await?;
    handle.cancelled.store(true, Ordering::SeqCst);
    kill_job(&handle);
    {
        let mut snap = handle.state.lock().await;
        if snap.status != "done" && snap.status != "error" {
            snap.status = "paused".into();
            snap.down_speed = 0;
            snap.eta_secs = None;
        }
    }
    persist(app, state).await;
    tracing::info!(id, "descarga web pausada por el usuario");
    Ok(())
}

pub async fn start(app: AppHandle, state: &AppState, id: u32) -> Result<(), String> {
    let handle = require_job(state, id).await?;
    {
        let snap = handle.state.lock().await;
        if matches!(
            snap.status.as_str(),
            "downloading" | "queued" | "checking" | "transcribing"
        ) {
            return Ok(());
        }
        if snap.status == "done" {
            return Err(tr!(
                "Esta descarga ya está completada.",
                "This download is already complete."
            ));
        }
    }

    let previous_error = {
        let snap = handle.state.lock().await;
        snap.error.clone().unwrap_or_default()
    };
    if looks_like_file_lock_error(&previous_error)
        && recover_locked_output(&handle, &previous_error).await
    {
        {
            let mut snap = handle.state.lock().await;
            snap.status = "done".into();
            snap.percent = 100.0;
            snap.error = None;
            snap.down_speed = 0;
            snap.eta_secs = None;
            if snap.total_bytes > 0 {
                snap.downloaded_bytes = snap.total_bytes;
            }
        }
        persist(&app, state).await;
        return Ok(());
    }

    handle.cancelled.store(false, Ordering::SeqCst);
    {
        let mut snap = handle.state.lock().await;
        snap.status = "queued".into();
        snap.error = None;
    }
    persist(&app, state).await;
    tracing::info!(id, "descarga web reanudada");
    spawn_job(app, handle);
    Ok(())
}

pub async fn forget(app: AppHandle, state: &AppState, id: u32) -> Result<(), String> {
    let handle = {
        let mut hub = state.media.lock().await;
        hub.jobs.remove(&id).ok_or_else(download_not_found)?
    };
    handle.cancelled.store(true, Ordering::SeqCst);
    kill_job(&handle);
    remove_archive(&app, &handle).await;
    persist(&app, state).await;
    tracing::info!(id, "descarga web quitada de la lista");
    Ok(())
}

async fn remove_archive(app: &AppHandle, handle: &MediaHandle) {
    let (id, url) = {
        let snap = handle.state.lock().await;
        (snap.id, snap.url.clone())
    };
    let _ = std::fs::remove_file(archive_path(app, id, &url));
}

pub async fn delete(app: AppHandle, state: &AppState, id: u32) -> Result<(), String> {
    let handle = {
        let mut hub = state.media.lock().await;
        hub.jobs.remove(&id).ok_or_else(download_not_found)?
    };
    handle.cancelled.store(true, Ordering::SeqCst);
    kill_job(&handle);
    remove_archive(&app, &handle).await;
    let download_dir = {
        let hub = state.downloads.lock().await;
        hub.download_dir.clone()
    };
    let snap = handle.state.lock().await;
    remove_job_files(&snap, &download_dir);
    drop(snap);
    persist(&app, state).await;
    tracing::info!(id, "descarga web borrada del disco");
    Ok(())
}

fn remove_job_files(snap: &MediaJobState, download_dir: &Path) {
    let out = PathBuf::from(&snap.output_dir);
    // La plantilla de yt-dlp crea una carpeta por vídeo o lista. Ahí viven el audio,
    // los subtítulos de la web y los que escribe Whisper. No es la carpeta general.
    if dedicated_job_folder(&out, download_dir) {
        let _ = std::fs::remove_dir_all(&out);
        return;
    }
    for file in &snap.files {
        let path = if Path::new(&file.name).is_absolute() {
            PathBuf::from(&file.name)
        } else {
            out.join(&file.name)
        };
        if let Some(dir) = path.parent() {
            if dedicated_job_folder(dir, download_dir) {
                let _ = std::fs::remove_dir_all(dir);
                continue;
            }
        }
        remove_with_parts(&path, &out);
        remove_stem_sidecars(&path, &out);
    }
}

/// Carpeta creada para esta descarga, dentro de la de descargas y distinta de ella.
fn dedicated_job_folder(folder: &Path, download_dir: &Path) -> bool {
    if !folder.is_dir() || download_dir.as_os_str().is_empty() {
        return false;
    }
    let (Ok(folder), Ok(root)) = (folder.canonicalize(), download_dir.canonicalize()) else {
        return false;
    };
    folder != root && folder.starts_with(&root)
}

fn remove_with_parts(path: &Path, output_dir: &Path) {
    if !path.starts_with(output_dir) {
        return;
    }
    let _ = std::fs::remove_file(path);
    let mut part = OsString::from(path.as_os_str());
    part.push(".part");
    let _ = std::fs::remove_file(Path::new(&part));
    let mut ytdl = OsString::from(path.as_os_str());
    ytdl.push(".ytdl");
    let _ = std::fs::remove_file(Path::new(&ytdl));
    if let Some(temp) = with_temp_component(path) {
        let _ = std::fs::remove_file(temp);
    }
}

/// Subtítulos, transcripciones y miniaturas que comparten el nombre del archivo
/// (`título [id].es.srt` junto a `título [id].mp3`).
fn remove_stem_sidecars(path: &Path, output_dir: &Path) {
    let Some(dir) = path.parent() else {
        return;
    };
    if !dir.starts_with(output_dir) {
        return;
    }
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return;
    };
    if stem.is_empty() {
        return;
    }
    let prefix = format!("{stem}.");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.eq_ignore_ascii_case(path.file_name().and_then(|n| n.to_str()).unwrap_or(""))
            || name
                .to_ascii_lowercase()
                .starts_with(&prefix.to_ascii_lowercase())
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{dedicated_job_folder, remove_job_files};
    use crate::downloads::media::hub::{ItemProgress, MediaJobState};
    use crate::downloads::model::{DownloadFile, MediaDownloadOptions};

    fn job(output_dir: &std::path::Path, names: &[&str]) -> MediaJobState {
        MediaJobState {
            id: 1,
            url: String::new(),
            name: String::new(),
            status: "done".into(),
            percent: 100.0,
            downloaded_bytes: 0,
            total_bytes: 0,
            down_speed: 0,
            eta_secs: None,
            error: None,
            output_dir: output_dir.to_string_lossy().into_owned(),
            files: names
                .iter()
                .enumerate()
                .map(|(index, name)| DownloadFile {
                    index: index as u32,
                    name: (*name).into(),
                    length: 1,
                    included: true,
                    downloaded: 1,
                })
                .collect(),
            options: MediaDownloadOptions::default(),
            stage: None,
            playlist_index: 0,
            playlist_count: 0,
            item: ItemProgress::default(),
        }
    }

    #[test]
    fn deleting_removes_the_title_folder_with_subs() {
        let root = std::env::temp_dir().join(format!("godconv-del-{}", uuid::Uuid::new_v4()));
        let folder = root.join("Estas preguntas");
        std::fs::create_dir_all(&folder).unwrap();
        let stem = "Estas preguntas [id]";
        std::fs::write(folder.join(format!("{stem}.mp3")), b"audio").unwrap();
        std::fs::write(folder.join(format!("{stem}.es.srt")), b"subs").unwrap();
        std::fs::write(folder.join(format!("{stem}.jpg")), b"thumb").unwrap();
        let snap = job(&folder, &[&format!("{stem}.mp3")]);
        remove_job_files(&snap, &root);
        assert!(!folder.exists(), "la carpeta de la descarga sigue ahí");
        assert!(root.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn deleting_in_the_shared_folder_keeps_other_files() {
        let root = std::env::temp_dir().join(format!("godconv-del-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let stem = "clip [id]";
        std::fs::write(root.join(format!("{stem}.mp3")), b"audio").unwrap();
        std::fs::write(root.join(format!("{stem}.es.srt")), b"subs").unwrap();
        std::fs::write(root.join("otro.mp3"), b"keep").unwrap();
        let snap = job(&root, &[&format!("{stem}.mp3")]);
        assert!(!dedicated_job_folder(&root, &root));
        remove_job_files(&snap, &root);
        assert!(!root.join(format!("{stem}.mp3")).exists());
        assert!(!root.join(format!("{stem}.es.srt")).exists());
        assert!(root.join("otro.mp3").exists());
        assert!(root.is_dir());
        let _ = std::fs::remove_dir_all(&root);
    }
}

fn join_notes(first: Option<String>, second: Option<String>) -> Option<String> {
    match (first, second) {
        (Some(a), Some(b)) => Some(format!("{a} {b}")),
        (Some(a), None) | (None, Some(a)) => Some(a),
        (None, None) => None,
    }
}

async fn require_job(state: &AppState, id: u32) -> Result<Arc<MediaHandle>, String> {
    let hub = state.media.lock().await;
    hub.jobs.get(&id).cloned().ok_or_else(download_not_found)
}

fn download_not_found() -> String {
    tr!("No encuentro esa descarga.", "Can't find that download.")
}
