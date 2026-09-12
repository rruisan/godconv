use std::collections::HashSet;
use std::path::{Path, PathBuf};

use librqbit::api::{Api, ApiTorrentListOpts, TorrentDetailsResponse, TorrentIdOrHash};
use librqbit::{
    AddTorrent, AddTorrentOptions, ListenerOptions, Session, SessionOptions,
    SessionPersistenceConfig, TorrentStats, TorrentStatsState,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::media;
use crate::AppState;

const CONFIG_FILE: &str = "downloads.json";

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DownloadsConfig {
    download_dir: Option<String>,
}

pub struct DownloadHub {
    pub api: Option<Api>,
    pub download_dir: PathBuf,
    pub init_error: Option<String>,
}

impl DownloadHub {
    pub fn new() -> Self {
        Self {
            api: None,
            download_dir: PathBuf::new(),
            init_error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadFile {
    pub index: u32,
    pub name: String,
    pub length: u64,
    pub included: bool,
    #[serde(default)]
    pub downloaded: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaDownloadOptions {
    #[serde(default = "default_media_quality")]
    pub quality: String,
    #[serde(default = "default_media_kind")]
    pub kind: String,
    #[serde(default = "default_media_container")]
    pub container: String,
    #[serde(default = "default_audio_format")]
    pub audio_format: String,
    #[serde(default = "default_subtitles")]
    pub subtitles: String,
    #[serde(default)]
    pub playlist: bool,
    #[serde(default)]
    pub embed_thumbnail: bool,
}

fn default_media_quality() -> String {
    "best".into()
}
fn default_media_kind() -> String {
    "video".into()
}
fn default_media_container() -> String {
    "mp4".into()
}
fn default_audio_format() -> String {
    "mp3".into()
}
fn default_subtitles() -> String {
    "none".into()
}

impl Default for MediaDownloadOptions {
    fn default() -> Self {
        Self {
            quality: default_media_quality(),
            kind: default_media_kind(),
            container: default_media_container(),
            audio_format: default_audio_format(),
            subtitles: default_subtitles(),
            playlist: false,
            embed_thumbnail: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TorrentDownloadOptions {
    #[serde(default)]
    pub start_paused: bool,
    pub sub_folder: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadItem {
    pub id: String,
    pub kind: String,
    pub engine_id: u32,
    pub name: String,
    pub info_hash: String,
    pub source: String,
    pub status: String,
    pub percent: f32,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub uploaded_bytes: u64,
    pub down_speed: u64,
    pub up_speed: u64,
    pub eta_secs: Option<u64>,
    pub error: Option<String>,
    pub output_dir: String,
    pub files: Vec<DownloadFile>,
    pub peers_live: u32,
    pub peers_seen: u32,
    pub media_options: Option<MediaDownloadOptions>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadSessionInfo {
    pub ready: bool,
    pub error: Option<String>,
    pub download_dir: String,
    pub down_speed: u64,
    pub up_speed: u64,
    pub torrent_count: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadsSnapshot {
    pub session: DownloadSessionInfo,
    pub items: Vec<DownloadItem>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadAddRequest {
    pub source: String,
    pub output_dir: Option<String>,
    pub kind: Option<String>,
    pub media: Option<MediaDownloadOptions>,
    pub torrent: Option<TorrentDownloadOptions>,
}

pub async fn initialize(app: AppHandle) {
    let download_dir = load_download_dir(&app);
    let persist_dir = persist_folder(&app);
    let state = app.state::<AppState>();
    if let Err(err) = std::fs::create_dir_all(&download_dir) {
        let mut hub = state.downloads.lock().await;
        hub.download_dir = download_dir;
        hub.init_error = Some(format!("No se pudo crear la carpeta de descargas: {err}"));
        return;
    }
    if let Err(err) = std::fs::create_dir_all(&persist_dir) {
        let mut hub = state.downloads.lock().await;
        hub.download_dir = download_dir;
        hub.init_error = Some(format!("No se pudo crear la carpeta de sesión: {err}"));
        return;
    }

    let opts = SessionOptions {
        persistence: Some(SessionPersistenceConfig::Json {
            folder: Some(persist_dir),
        }),
        fastresume: true,
        listen: Some(ListenerOptions {
            enable_upnp_port_forwarding: true,
            ..Default::default()
        }),
        client_name_and_version: Some(format!("GodConv {}", env!("CARGO_PKG_VERSION"))),
        ..Default::default()
    };

    let result = Session::new_with_opts(download_dir.clone(), opts).await;
    let mut hub = state.downloads.lock().await;
    hub.download_dir = download_dir;
    match result {
        Ok(session) => hub.api = Some(Api::new(session, None)),
        Err(err) => hub.init_error = Some(format!("{err:#}")),
    }
}

fn app_data_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("godconv"))
}

fn persist_folder(app: &AppHandle) -> PathBuf {
    app_data_dir(app).join("torrents")
}

fn config_path(app: &AppHandle) -> PathBuf {
    app_data_dir(app).join(CONFIG_FILE)
}

fn default_download_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .download_dir()
        .unwrap_or_else(|_| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
        .join("godconv")
}

fn load_download_dir(app: &AppHandle) -> PathBuf {
    let path = config_path(app);
    if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(cfg) = serde_json::from_str::<DownloadsConfig>(&raw) {
            if let Some(dir) = cfg.download_dir {
                let trimmed = dir.trim();
                if !trimmed.is_empty() {
                    return PathBuf::from(trimmed);
                }
            }
        }
    }
    default_download_dir(app)
}

fn save_download_dir(app: &AppHandle, dir: &Path) -> Result<(), String> {
    if let Some(parent) = config_path(app).parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let cfg = DownloadsConfig {
        download_dir: Some(dir.to_string_lossy().into_owned()),
    };
    std::fs::write(
        config_path(app),
        serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

fn looks_like_torrent_source(source: &str) -> bool {
    let s = source.trim();
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("magnet:") || looks_like_infohash(s) {
        return true;
    }
    if Path::new(s).is_file() {
        return true;
    }
    let no_query = lower.split(['?', '#']).next().unwrap_or(&lower);
    no_query.ends_with(".torrent")
}

fn looks_like_infohash(source: &str) -> bool {
    let s = source.trim();
    let hex = s.len() == 40 && s.chars().all(|c| c.is_ascii_hexdigit());
    let b32 = s.len() == 32
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() && !"01iloILO".contains(c));
    hex || b32
}

fn parse_add_source(source: &str) -> Result<AddTorrent<'static>, String> {
    let s = source.trim();
    if s.is_empty() {
        return Err("Pega un magnet, un enlace .torrent o elige un archivo.".into());
    }
    let path = Path::new(s);
    if path.is_file() {
        let bytes = std::fs::read(path).map_err(|e| format!("No se pudo leer el .torrent: {e}"))?;
        if bytes.is_empty() {
            return Err("El archivo .torrent está vacío.".into());
        }
        return Ok(AddTorrent::TorrentFileBytes(bytes.into()));
    }

    let lower = s.to_ascii_lowercase();
    if lower.starts_with("magnet:") || lower.starts_with("http://") || lower.starts_with("https://")
    {
        return Ok(AddTorrent::from_url(s.to_string()));
    }
    if looks_like_infohash(s) {
        return Ok(AddTorrent::from_url(format!("magnet:?xt=urn:btih:{s}")));
    }
    Err(
        "No reconozco esa fuente. Usa un enlace de vídeo, magnet, infohash, .torrent o un HTTP al .torrent."
            .into(),
    )
}

fn mbps_to_bps(mbps: f64) -> u64 {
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

fn map_item(details: TorrentDetailsResponse) -> DownloadItem {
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
                if stats.finished { 100.0 } else { 0.0 }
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
            (
                "queued".into(),
                0.0,
                0,
                0,
                0,
                0,
                0,
                None,
                None,
            )
        };

    let file_progress = stats
        .as_ref()
        .map(|s| s.file_progress.as_slice())
        .unwrap_or(&[]);
    let (peers_live, peers_seen) = stats
        .as_ref()
        .and_then(|s| s.live.as_ref())
        .map(|live| (live.snapshot.peer_stats.live, live.snapshot.peer_stats.seen))
        .unwrap_or((0, 0));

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
        peers_seen,
        media_options: None,
    }
}

async fn require_api(state: &AppState) -> Result<Api, String> {
    let hub = state.downloads.lock().await;
    if let Some(err) = hub.init_error.as_ref() {
        return Err(format!("No se pudo iniciar el motor de descargas: {err}"));
    }
    hub.api
        .clone()
        .ok_or_else(|| "Inicializando motor de descargas…".into())
}

fn torrent_id(id: u32) -> TorrentIdOrHash {
    TorrentIdOrHash::from(id as usize)
}

#[tauri::command]
pub async fn downloads_snapshot(state: State<'_, AppState>) -> Result<DownloadsSnapshot, String> {
    let (download_dir, error, api) = {
        let hub = state.downloads.lock().await;
        (
            hub.download_dir.to_string_lossy().into_owned(),
            hub.init_error.clone(),
            hub.api.clone(),
        )
    };

    let (mut media_items, media_speed) = media::snapshot_items(&state).await;
    let ready = !download_dir.trim().is_empty();

    let Some(api) = api else {
        return Ok(DownloadsSnapshot {
            session: DownloadSessionInfo {
                ready,
                error,
                download_dir,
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
    let torrent_count = items.len() as u32;
    items.append(&mut media_items);
    let stats = api.api_session_stats();
    Ok(DownloadsSnapshot {
        session: DownloadSessionInfo {
            ready,
            error: None,
            download_dir,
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
        return Err("Elige una carpeta de descargas.".into());
    }
    std::fs::create_dir_all(&path).map_err(|e| format!("No se pudo crear la carpeta: {e}"))?;
    save_download_dir(&app, &path)?;
    let mut hub = state.downloads.lock().await;
    hub.download_dir = path.clone();
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn downloads_add(
    app: AppHandle,
    state: State<'_, AppState>,
    req: DownloadAddRequest,
) -> Result<DownloadItem, String> {
    let output_folder = resolve_output_folder(&state, req.output_dir.as_deref()).await;
    let kind = req.kind.as_deref().unwrap_or("").trim().to_ascii_lowercase();
    match kind.as_str() {
        "media" => {
            if looks_like_torrent_source(&req.source) {
                return Err("Eso parece un torrent. Cambia a la pestaña Torrent.".into());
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
                return Err("Esa URL es de vídeo. Cambia a la pestaña Web y vídeo.".into());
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
pub async fn torrent_add(
    state: State<'_, AppState>,
    req: DownloadAddRequest,
) -> Result<DownloadItem, String> {
    if media::is_media_url(&req.source) && !looks_like_torrent_source(&req.source) {
        return Err("Esa URL es de vídeo. Usa la pestaña Web y vídeo.".into());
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

async fn resolve_output_folder(state: &AppState, output_dir: Option<&str>) -> String {
    let hub = state.downloads.lock().await;
    output_dir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| hub.download_dir.to_string_lossy().into_owned())
}

async fn torrent_add_inner(
    state: &AppState,
    source: String,
    output_folder: String,
    opts: TorrentDownloadOptions,
) -> Result<DownloadItem, String> {
    let api = require_api(state).await?;
    let add = parse_add_source(&source)?;
    let folder = match opts
        .sub_folder
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(sub) => Path::new(&output_folder).join(sub),
        None => PathBuf::from(&output_folder),
    };
    let folder_str = folder.to_string_lossy().into_owned();
    if !folder_str.trim().is_empty() {
        std::fs::create_dir_all(&folder)
            .map_err(|e| format!("No se pudo crear la carpeta de salida: {e}"))?;
    }

    let added = api
        .api_add_torrent(
            add,
            Some(AddTorrentOptions {
                overwrite: true,
                paused: opts.start_paused,
                output_folder: Some(folder_str),
                ..Default::default()
            }),
        )
        .await
        .map_err(|e| e.to_string())?;

    let mut details = added.details;
    if details.stats.is_none() {
        if let Some(id) = added.id.or(details.id) {
            if let Ok(stats) = api.api_stats_v1(torrent_id(id as u32)) {
                details.stats = Some(stats);
            }
        }
    }
    Ok(map_item(details))
}

#[tauri::command]
pub async fn torrent_pause(state: State<'_, AppState>, id: u32) -> Result<(), String> {
    let api = require_api(&state).await?;
    api.api_torrent_action_pause(torrent_id(id))
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn torrent_start(state: State<'_, AppState>, id: u32) -> Result<(), String> {
    let api = require_api(&state).await?;
    api.api_torrent_action_start(torrent_id(id))
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn torrent_forget(state: State<'_, AppState>, id: u32) -> Result<(), String> {
    let api = require_api(&state).await?;
    api.api_torrent_action_forget(torrent_id(id))
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn torrent_delete(state: State<'_, AppState>, id: u32) -> Result<(), String> {
    let api = require_api(&state).await?;
    api.api_torrent_action_delete(torrent_id(id))
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn torrent_set_files(
    state: State<'_, AppState>,
    id: u32,
    only_files: Vec<u32>,
) -> Result<(), String> {
    let api = require_api(&state).await?;
    let set: HashSet<usize> = only_files.into_iter().map(|i| i as usize).collect();
    api.api_torrent_action_update_only_files(torrent_id(id), &set)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{looks_like_infohash, looks_like_torrent_source};

    #[test]
    fn infohash_detection() {
        assert!(looks_like_infohash("cab507494d02ebb1178b38f2e9d7be299c86b862"));
        assert!(!looks_like_infohash("not-a-hash"));
    }

    #[test]
    fn torrent_source_detection() {
        assert!(looks_like_torrent_source("magnet:?xt=urn:btih:abc"));
        assert!(looks_like_torrent_source(
            "https://example.com/file.torrent"
        ));
        assert!(!looks_like_torrent_source(
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        ));
    }
}
