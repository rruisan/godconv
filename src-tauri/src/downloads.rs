use std::collections::{HashMap, HashSet};
use std::net::{Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use librqbit::api::{Api, ApiTorrentListOpts, TorrentDetailsResponse, TorrentIdOrHash};
use librqbit::{
    AddTorrent, AddTorrentOptions, ConnectionOptions, ListenerMode, ListenerOptions,
    PeerConnectionOptions, Session, SessionOptions, SessionPersistenceConfig, TorrentStats,
    TorrentStatsState,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tokio::io::AsyncReadExt;
use uuid::Uuid;

use crate::archives;
use crate::media;
use crate::ocr_packs::{self, OcrInstallStatus, OcrPackOffer};
use crate::paths;
use crate::pgs_ocr;
use crate::probe;
use crate::selective_storage;
use crate::tracks;
use crate::AppState;

const CONFIG_FILE: &str = "downloads.json";
const EXTRACT_FILE: &str = "torrent-extracts.json";
const UNPACKED_FILE: &str = "unpacked-archives.json";
const COMPLETE_FILE: &str = "torrent-complete.json";
const OCR_DECLINED_FILE: &str = "ocr-declined.json";
const LISTEN_PORT: u16 = 16881;
const VIDEO_EXTS: &[&str] = &[
    ".mkv", ".mp4", ".avi", ".m4v", ".mov", ".webm", ".ts", ".m2ts", ".wmv", ".flv",
];
const AUDIO_EXTS: &[&str] = &[
    ".mp3", ".flac", ".m4a", ".aac", ".ogg", ".opus", ".wav", ".wma",
];
const SUB_EXTS: &[&str] = &[
    ".srt", ".vtt", ".ass", ".ssa", ".sub", ".idx", ".sup", ".ttml", ".lrc", ".sbv",
];

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DownloadsConfig {
    download_dir: Option<String>,
}

pub struct DownloadHub {
    pub api: Option<Api>,
    pub download_dir: PathBuf,
    pub init_error: Option<String>,
    extracts: HashMap<String, TorrentExtractRecord>,
    extract_path: PathBuf,
    unpacked: HashSet<String>,
    unpacked_path: PathBuf,
    unpacking: HashSet<String>,
    /// Torrents añadidos que aún esperan el diálogo de selección.
    staged: HashSet<u32>,
    prepares: HashMap<String, TorrentPrepare>,
    /// Paquetes OCR que el usuario dijo que no quiere instalar.
    ocr_declined: HashSet<String>,
    /// Paquetes OCR que fallaron en esta sesión; no se vuelven a pedir hasta reiniciar.
    ocr_skip: HashSet<String>,
    /// Torrents que se vieron completos y dónde estaban sus archivos.
    completed: HashMap<String, CompletedRecord>,
    completed_path: PathBuf,
    /// Torrents con archivos que faltan que ya se pausaron para que no se vuelvan a bajar.
    missing_paused: HashSet<String>,
}

/// Archivos de un torrent que se vio completo; sirve para notar si luego desaparecen.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct CompletedRecord {
    output_dir: String,
    files: Vec<(String, u64)>,
    #[serde(default)]
    missing: Vec<String>,
}

fn torrent_disk_path(output_dir: &str, name: &str) -> PathBuf {
    if Path::new(name).is_absolute() {
        PathBuf::from(name)
    } else {
        tracks::torrent_file_path(output_dir, name)
    }
}

fn missing_names(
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

fn load_completed(path: &Path) -> HashMap<String, CompletedRecord> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_completed(path: &Path, map: &HashMap<String, CompletedRecord>) {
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
    fn save_completed(&self) {
        save_completed(&self.completed_path, &self.completed);
    }
}

impl DownloadHub {
    pub fn new() -> Self {
        Self {
            api: None,
            download_dir: PathBuf::new(),
            init_error: None,
            extracts: HashMap::new(),
            extract_path: PathBuf::new(),
            unpacked: HashSet::new(),
            unpacked_path: PathBuf::new(),
            unpacking: HashSet::new(),
            staged: HashSet::new(),
            prepares: HashMap::new(),
            ocr_declined: HashSet::new(),
            ocr_skip: HashSet::new(),
            completed: HashMap::new(),
            completed_path: PathBuf::new(),
            missing_paused: HashSet::new(),
        }
    }

    fn ocr_declined_path(&self) -> Option<PathBuf> {
        (!self.extract_path.as_os_str().is_empty())
            .then(|| self.extract_path.with_file_name(OCR_DECLINED_FILE))
    }

    fn load_ocr_declined(&mut self) {
        let Some(path) = self.ocr_declined_path() else {
            return;
        };
        if let Ok(raw) = std::fs::read_to_string(path) {
            if let Ok(list) = serde_json::from_str::<Vec<String>>(&raw) {
                self.ocr_declined = list.into_iter().collect();
            }
        }
    }

    fn save_ocr_declined(&self) {
        let Some(path) = self.ocr_declined_path() else {
            return;
        };
        let mut list: Vec<&String> = self.ocr_declined.iter().collect();
        list.sort();
        if let Ok(json) = serde_json::to_string_pretty(&list) {
            let _ = std::fs::write(path, json);
        }
    }

    /// Los trabajos que esperaban la decisión sobre el OCR vuelven a la cola.
    fn release_ocr_waits(&mut self) -> bool {
        let mut any = false;
        for rec in self.extracts.values_mut() {
            if rec.status == "needs_ocr" {
                rec.status = "pending".into();
                rec.ocr_offer.clear();
                any = true;
            }
        }
        if any {
            self.save_extracts();
        }
        any
    }

    fn load_unpacked(&mut self) {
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

    fn was_unpacked(&self, path: &Path) -> bool {
        self.unpacked.contains(&path.to_string_lossy().into_owned())
    }

    fn load_extracts(&mut self) {
        let Ok(raw) = std::fs::read_to_string(&self.extract_path) else {
            return;
        };
        if let Ok(map) = serde_json::from_str::<HashMap<String, TorrentExtractRecord>>(&raw) {
            self.extracts = map;
        } else if let Ok(list) = serde_json::from_str::<Vec<TorrentExtractRecord>>(&raw) {
            self.extracts = list
                .into_iter()
                .map(|rec| (rec.info_hash.clone(), rec))
                .collect();
        }
        for rec in self.extracts.values_mut() {
            if rec.status == "extracting" || rec.status == "needs_ocr" {
                rec.status = "pending".into();
                rec.ocr_offer.clear();
            }
        }
        self.load_ocr_declined();
    }

    fn save_extracts(&self) {
        if self.extract_path.as_os_str().is_empty() {
            return;
        }
        if let Some(parent) = self.extract_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let Ok(json) = serde_json::to_string_pretty(&self.extracts) else {
            return;
        };
        let _ = std::fs::write(&self.extract_path, json);
    }

    /// `false` si ya hay una extracción en marcha para ese torrent.
    fn remember_extract(
        &mut self,
        hash: &str,
        extract_audio: &str,
        extract_subtitles: &str,
        audio_quality: &str,
    ) -> bool {
        let hash = hash.trim();
        let audio = tracks::normalize_mode(extract_audio);
        let subs = tracks::normalize_mode(extract_subtitles);
        if hash.is_empty() || (!tracks::wants_mode(&audio) && !tracks::wants_mode(&subs)) {
            return true;
        }
        if let Some(rec) = self.extracts.get_mut(hash) {
            if rec.status == "extracting" {
                match rec.control.as_ref() {
                    // Trabajando de verdad: no se pisa.
                    Some(ctl) if ctl.is_active() => return false,
                    // Solo esperaba turno: la nueva petición lo sustituye.
                    Some(ctl) => ctl.cancel(),
                    None => {}
                }
                rec.control = None;
            }
        }
        let quality = {
            let q = audio_quality.trim().to_ascii_lowercase();
            if q == "media" || q == "original" {
                q
            } else {
                "alta".into()
            }
        };
        let rec = self
            .extracts
            .entry(hash.to_string())
            .or_insert_with(|| TorrentExtractRecord {
                info_hash: hash.to_string(),
                extract_audio: audio.clone(),
                extract_subtitles: subs.clone(),
                extract_audio_quality: quality.clone(),
                status: "pending".into(),
                error: None,
                extracted_files: Vec::new(),
                notes: Vec::new(),
                ocr_offer: Vec::new(),
                ocr_suggest: Vec::new(),
                control: None,
            });
        rec.info_hash = hash.to_string();
        rec.extract_audio = audio;
        rec.extract_subtitles = subs;
        rec.extract_audio_quality = quality;
        rec.status = "pending".into();
        rec.error = None;
        rec.notes.clear();
        rec.ocr_offer.clear();
        rec.ocr_suggest.clear();
        self.save_extracts();
        true
    }

    fn forget_extract(&mut self, hash: &str) {
        if self.extracts.remove(hash).is_some() {
            self.save_extracts();
        }
    }

    fn extract_control(&self, hash: &str) -> Option<tracks::ExtractControl> {
        self.extracts.get(hash).and_then(|rec| rec.control.clone())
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
    #[serde(default = "default_sub_langs")]
    pub sub_langs: String,
    #[serde(default = "default_true")]
    pub auto_subs: bool,
    #[serde(default = "default_audio_quality")]
    pub audio_quality: String,
    #[serde(default)]
    pub embed_chapters: bool,
    #[serde(default)]
    pub sponsorblock: bool,
}

fn default_sub_langs() -> String {
    "es.*,en.*".into()
}
fn default_true() -> bool {
    true
}
fn default_audio_quality() -> String {
    "0".into()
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
            sub_langs: default_sub_langs(),
            auto_subs: true,
            audio_quality: default_audio_quality(),
            embed_chapters: false,
            sponsorblock: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TorrentDownloadOptions {
    #[serde(default)]
    pub start_paused: bool,
    #[serde(default)]
    pub auto_start: bool,
    #[serde(default)]
    pub skip_samples: bool,
    #[serde(default = "default_file_filter")]
    pub file_filter: String,
    pub sub_folder: Option<String>,
    #[serde(default = "extract_none", deserialize_with = "de_extract_mode")]
    pub extract_audio: String,
    #[serde(default = "extract_none", deserialize_with = "de_extract_mode")]
    pub extract_subtitles: String,
    #[serde(default = "default_extract_quality")]
    pub extract_audio_quality: String,
}

struct TorrentPrepare {
    cancelled: bool,
    engine_id: Option<u32>,
    item: Option<DownloadItem>,
    error: Option<String>,
    output_dir: String,
    source: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TorrentPrepareStatus {
    pub token: String,
    pub phase: String,
    pub error: Option<String>,
    pub item: Option<DownloadItem>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TorrentPrepareRequest {
    pub source: String,
    pub output_dir: Option<String>,
    pub sub_folder: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TorrentCommitRequest {
    pub token: String,
    pub only_files: Vec<u32>,
    pub start: bool,
    pub output_dir: String,
    pub extract_audio: String,
    pub extract_subtitles: String,
    pub extract_audio_quality: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TorrentExtractRecord {
    pub info_hash: String,
    #[serde(default = "extract_none", deserialize_with = "de_extract_mode")]
    pub extract_audio: String,
    #[serde(default = "extract_none", deserialize_with = "de_extract_mode")]
    pub extract_subtitles: String,
    #[serde(default = "default_extract_quality")]
    pub extract_audio_quality: String,
    #[serde(default = "default_extract_status")]
    pub status: String,
    pub error: Option<String>,
    #[serde(default)]
    pub extracted_files: Vec<String>,
    #[serde(default)]
    pub notes: Vec<String>,
    /// Paquetes OCR que faltan; el trabajo espera (`needs_ocr`) a que el usuario decida.
    #[serde(default)]
    pub ocr_offer: Vec<OcrPackOffer>,
    /// Paquetes que habrían dado texto exacto en la última extracción.
    #[serde(default)]
    pub ocr_suggest: Vec<OcrPackOffer>,
    /// Solo existe mientras hay un trabajo vivo; no se persiste.
    #[serde(skip)]
    pub control: Option<tracks::ExtractControl>,
}

fn extract_none() -> String {
    "none".into()
}

fn default_file_filter() -> String {
    "all".into()
}

fn default_extract_quality() -> String {
    "alta".into()
}

fn de_extract_mode<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let value = serde_json::Value::deserialize(deserializer).unwrap_or(serde_json::Value::Null);
    Ok(match value {
        serde_json::Value::Bool(true) => "original".into(),
        serde_json::Value::Bool(false) | serde_json::Value::Null => "none".into(),
        serde_json::Value::String(s) => tracks::normalize_mode(&s),
        _ => "none".into(),
    })
}

fn default_extract_status() -> String {
    "pending".into()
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
    pub peers_connecting: u32,
    pub peers_seen: u32,
    pub media_options: Option<MediaDownloadOptions>,
    #[serde(default)]
    pub extract_audio: String,
    #[serde(default)]
    pub extract_subtitles: String,
    #[serde(default)]
    pub extract_audio_quality: String,
    pub extract_status: Option<String>,
    pub extract_error: Option<String>,
    #[serde(default)]
    pub extracted_files: Vec<String>,
    pub extract_stage: Option<String>,
    /// Vídeo en curso y total de la extracción en marcha.
    pub extract_video: Option<u32>,
    pub extract_videos: Option<u32>,
    /// Avance (0-100) del paso de extracción en curso.
    pub extract_step_percent: Option<u32>,
    #[serde(default)]
    pub extract_notes: Vec<String>,
    #[serde(default)]
    pub extract_ocr_offer: Vec<OcrPackOffer>,
    #[serde(default)]
    pub extract_ocr_suggest: Vec<OcrPackOffer>,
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
    let extract_path = app_data_dir(&app).join(EXTRACT_FILE);
    let unpacked_path = app_data_dir(&app).join(UNPACKED_FILE);
    let state = app.state::<AppState>();
    if let Err(err) = std::fs::create_dir_all(&download_dir) {
        let mut hub = state.downloads.lock().await;
        hub.download_dir = download_dir;
        hub.extract_path = extract_path.clone();
        hub.unpacked_path = unpacked_path.clone();
        hub.load_extracts();
        hub.load_unpacked();
        hub.init_error = Some(format!("No se pudo crear la carpeta de descargas: {err}"));
        return;
    }
    if let Err(err) = std::fs::create_dir_all(&persist_dir) {
        let mut hub = state.downloads.lock().await;
        hub.download_dir = download_dir;
        hub.extract_path = extract_path.clone();
        hub.unpacked_path = unpacked_path.clone();
        hub.load_extracts();
        hub.load_unpacked();
        hub.init_error = Some(format!("No se pudo crear la carpeta de sesión: {err}"));
        return;
    }

    // Antes de arrancar el motor: al iniciarse recrea los archivos que faltan y ya no se vería.
    let completed_path = app_data_dir(&app).join(COMPLETE_FILE);
    let mut completed = load_completed(&completed_path);
    for rec in completed.values_mut() {
        rec.missing = missing_names(&rec.output_dir, &rec.files, |_| true);
    }
    save_completed(&completed_path, &completed);

    let result = start_bt_session(download_dir.clone(), persist_dir).await;
    let mut hub = state.downloads.lock().await;
    hub.completed = completed;
    hub.completed_path = completed_path;
    hub.download_dir = download_dir;
    hub.extract_path = extract_path;
    hub.unpacked_path = unpacked_path;
    hub.load_extracts();
    hub.load_unpacked();
    match result {
        Ok(session) => {
            let api = Api::new(session, None);
            hub.api = Some(api.clone());
            drop(hub);
            hide_loaded_torrents(&api);
        }
        Err(err) => hub.init_error = Some(err),
    }
}

fn hide_extra_files(item: &DownloadItem) {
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

fn hide_loaded_torrents(api: &Api) {
    let torrents = api
        .api_torrent_list_ext(ApiTorrentListOpts { with_stats: false })
        .torrents;
    for details in torrents {
        let mut item = map_item(details);
        fill_torrent_files(api, &mut item);
        hide_extra_files(&item);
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

fn is_strong_title(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty() && trimmed != "descarga" && !looks_like_infohash(trimmed)
}

fn guess_torrent_title(source: &str) -> String {
    let s = source.trim();
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("magnet:") {
        if let Some(dn) = magnet_dn(s) {
            return dn;
        }
        if let Some(hash) = magnet_hash(s) {
            return hash;
        }
    }
    let path = Path::new(s);
    if path.is_file() {
        if let Ok(bytes) = std::fs::read(path) {
            if let Some(name) = torrent_info_name(&bytes) {
                return name;
            }
        }
        if let Some(stem) = path.file_stem().and_then(|n| n.to_str()) {
            if !stem.is_empty() {
                return stem.to_string();
            }
        }
    }
    if let Some(file) = url_basename(s) {
        let trimmed = file
            .trim_end_matches(".torrent")
            .trim_end_matches(".TORRENT");
        if !trimmed.is_empty() && trimmed != file {
            return paths::percent_decode(trimmed);
        }
    }
    "descarga".into()
}

fn magnet_dn(source: &str) -> Option<String> {
    let query = source.split_once('?')?.1;
    for part in query.split('&') {
        if let Some(value) = part.strip_prefix("dn=") {
            let decoded = paths::percent_decode(value);
            let decoded = decoded.trim();
            if !decoded.is_empty() {
                return Some(decoded.to_string());
            }
        }
    }
    None
}

fn magnet_hash(source: &str) -> Option<String> {
    let query = source.split_once('?').map(|(_, q)| q).unwrap_or(source);
    for part in query.split('&') {
        if let Some(value) = part.strip_prefix("xt=urn:btih:") {
            let hash = value.split('&').next().unwrap_or(value).trim();
            if !hash.is_empty() {
                return Some(hash.to_string());
            }
        }
    }
    None
}

fn url_basename(source: &str) -> Option<String> {
    let no_query = source.split(['?', '#']).next().unwrap_or(source);
    let name = no_query.rsplit(['/', '\\']).next().unwrap_or("");
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

fn torrent_info_name(bytes: &[u8]) -> Option<String> {
    let needle = b"4:name";
    let mut idx = 0usize;
    while idx + needle.len() < bytes.len() {
        if &bytes[idx..idx + needle.len()] != needle {
            idx += 1;
            continue;
        }
        let at = idx + needle.len();
        let rest = bytes.get(at..)?;
        let mut n = 0usize;
        let mut i = 0usize;
        while i < rest.len() && rest[i].is_ascii_digit() {
            n = n
                .saturating_mul(10)
                .saturating_add((rest[i] - b'0') as usize);
            i += 1;
            if n > 1024 {
                break;
            }
        }
        if i < rest.len() && rest[i] == b':' && n > 0 && n <= 512 {
            let start = at + i + 1;
            let end = start.checked_add(n)?;
            if let Ok(text) = std::str::from_utf8(bytes.get(start..end)?) {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
        idx = at;
    }
    None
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
    }
}

fn apply_extract(item: &mut DownloadItem, extracts: &HashMap<String, TorrentExtractRecord>) {
    let Some(rec) = extracts.get(&item.info_hash) else {
        return;
    };
    item.extract_audio = rec.extract_audio.clone();
    item.extract_subtitles = rec.extract_subtitles.clone();
    item.extract_audio_quality = rec.extract_audio_quality.clone();
    item.extracted_files = rec.extracted_files.clone();
    item.extract_notes = rec.notes.clone();
    item.extract_ocr_offer = rec.ocr_offer.clone();
    item.extract_ocr_suggest = rec.ocr_suggest.clone();
    if !download_fully_complete(item) && rec.status != "done" && rec.status != "extracting" {
        item.extract_status = Some("pending".into());
        item.extract_error = None;
        return;
    }
    item.extract_status = Some(rec.status.clone());
    item.extract_error = rec.error.clone();
    item.extract_stage = if rec.status == "extracting" {
        rec.control.as_ref().and_then(|ctl| ctl.stage())
    } else {
        None
    };
    if rec.status == "extracting" {
        if let Some((current, total)) = rec.control.as_ref().and_then(|ctl| ctl.videos()) {
            item.extract_video = Some(current);
            item.extract_videos = Some(total);
        }
        item.extract_step_percent = rec.control.as_ref().and_then(|ctl| ctl.step_percent());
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
pub async fn downloads_snapshot(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<DownloadsSnapshot, String> {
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
        kick_archive_jobs(&app, &media_items).await;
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
    for item in &mut items {
        fill_torrent_files(&api, item);
    }
    let mut to_pause = Vec::new();
    let (extracts, staged) = {
        let mut hub = state.downloads.lock().await;
        for item in &mut items {
            if track_completion(&mut hub, item) {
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
    kick_archive_jobs(&app, &items).await;
    kick_pending_extracts(&app, &items).await;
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
    let kind = req
        .kind
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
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
pub async fn torrent_prepare(
    app: AppHandle,
    state: State<'_, AppState>,
    req: TorrentPrepareRequest,
) -> Result<TorrentPrepareStatus, String> {
    let source = req.source.trim().to_string();
    if source.is_empty() {
        return Err("Pega un magnet, un enlace .torrent o elige un archivo.".into());
    }
    if media::is_media_url(&source) && !looks_like_torrent_source(&source) {
        return Err("Esa URL es de vídeo. Usa la pestaña Web y vídeo.".into());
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
    let job = hub
        .prepares
        .get(&token)
        .ok_or_else(|| "Esa vista previa ya no está.".to_string())?;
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
        return Err("Marca al menos un archivo.".into());
    }
    let output_dir = req.output_dir.trim().to_string();
    if output_dir.is_empty() {
        return Err("Elige una carpeta de destino.".into());
    }
    let (source, info_hash) = {
        let hub = state.downloads.lock().await;
        let job = hub
            .prepares
            .get(&req.token)
            .ok_or_else(|| "Esa vista previa ya no está.".to_string())?;
        if job.error.is_some() {
            return Err(job
                .error
                .clone()
                .unwrap_or_else(|| "No se pudo leer el torrent.".into()));
        }
        if job.item.is_none() {
            return Err("Sigo obteniendo los metadatos. Espera un momento.".into());
        }
        let info_hash = job.item.as_ref().map(|item| item.info_hash.clone());
        (job.source.clone(), info_hash)
    };

    let only: Vec<usize> = req.only_files.into_iter().map(|id| id as usize).collect();
    // La vista previa solo lee metadatos. El torrent se crea aquí, ya con la
    // selección, para no dejar en disco el resto de la carpeta.
    let item =
        match stage_torrent_add(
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
            Err(err) if err.contains("ya está en la cola") => {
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
            Err(err) => return Err(err),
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

fn prepare_status(token: &str, job: &TorrentPrepare) -> TorrentPrepareStatus {
    if let Some(err) = job.error.clone() {
        return TorrentPrepareStatus {
            token: token.to_string(),
            phase: "error".into(),
            error: Some(err),
            item: None,
        };
    }
    if job.cancelled && job.item.is_none() {
        return TorrentPrepareStatus {
            token: token.to_string(),
            phase: "cancelled".into(),
            error: None,
            item: None,
        };
    }
    if let Some(item) = job.item.clone() {
        return TorrentPrepareStatus {
            token: token.to_string(),
            phase: "ready".into(),
            error: None,
            item: Some(item),
        };
    }
    TorrentPrepareStatus {
        token: token.to_string(),
        phase: "resolving".into(),
        error: None,
        item: None,
    }
}

async fn finish_prepare(state: &AppState, token: &str, result: Result<DownloadItem, String>) {
    match result {
        Ok(item) => {
            let mut hub = state.downloads.lock().await;
            let cancelled = hub
                .prepares
                .get(token)
                .map(|job| job.cancelled)
                .unwrap_or(true);
            if cancelled || !hub.prepares.contains_key(token) {
                hub.prepares.remove(token);
            } else if let Some(job) = hub.prepares.get_mut(token) {
                job.engine_id = None;
                job.output_dir = item.output_dir.clone();
                job.item = Some(item);
            }
        }
        Err(err) => {
            let mut hub = state.downloads.lock().await;
            let cancelled = hub
                .prepares
                .get(token)
                .map(|job| job.cancelled)
                .unwrap_or(true);
            if cancelled {
                hub.prepares.remove(token);
            } else if let Some(job) = hub.prepares.get_mut(token) {
                job.error = Some(err);
            }
        }
    }
}

async fn list_torrent_files(
    api: &Api,
    source: &str,
    output_folder: &str,
) -> Result<DownloadItem, String> {
    let add = parse_add_source(source)?;
    let added = api
        .api_add_torrent(
            add,
            Some(torrent_add_opts(
                output_folder.to_string(),
                None,
                true,
                true,
            )),
        )
        .await
        .map_err(|e| e.to_string())?;
    Ok(map_item(added.details))
}

fn torrent_add_opts(
    output_folder: String,
    only_files: Option<Vec<usize>>,
    paused: bool,
    list_only: bool,
) -> AddTorrentOptions {
    AddTorrentOptions {
        overwrite: true,
        paused,
        list_only,
        output_folder: Some(output_folder),
        only_files,
        peer_opts: Some(PeerConnectionOptions {
            connect_timeout: Some(Duration::from_secs(20)),
            read_write_timeout: Some(Duration::from_secs(20)),
            keep_alive_interval: Some(Duration::from_secs(20)),
        }),
        peer_limit: Some(200),
        ..Default::default()
    }
}

fn selected_file_indexes(
    files: &[DownloadFile],
    opts: &TorrentDownloadOptions,
) -> Option<Vec<usize>> {
    if !torrent_needs_file_filter(opts) {
        return None;
    }
    let include_subs = tracks::wants_mode(&opts.extract_subtitles);
    let ids: Vec<usize> = files
        .iter()
        .filter(|file| {
            if opts.skip_samples && is_sample_file(&file.name) {
                return false;
            }
            if include_subs && is_subtitle_file(&file.name) {
                return true;
            }
            matches_file_filter(&file.name, &opts.file_filter)
        })
        .map(|file| file.index as usize)
        .collect();
    if ids.is_empty() || ids.len() == files.len() {
        None
    } else {
        Some(ids)
    }
}

async fn stage_torrent_add(
    state: &AppState,
    source: &str,
    output_folder: String,
    only_files: Option<Vec<usize>>,
    start: bool,
) -> Result<DownloadItem, String> {
    let api = require_api(state).await?;
    let add = parse_add_source(source)?;
    if !output_folder.trim().is_empty() {
        std::fs::create_dir_all(&output_folder)
            .map_err(|e| format!("No se pudo crear la carpeta de salida: {e}"))?;
    }
    let before = existing_engine_ids(&api);
    let added = api
        .api_add_torrent(
            add,
            // Si se añade en pausa y se arranca después, un `start` que llegue mientras
            // el motor aún comprueba los archivos no hace nada y el torrent se queda parado.
            Some(torrent_add_opts(output_folder, only_files, !start, false)),
        )
        .await
        .map_err(|e| e.to_string())?;
    let id = added
        .id
        .or(added.details.id)
        .ok_or_else(|| "El motor no devolvió un id de torrent.".to_string())?;
    let engine_id = u32::try_from(id).map_err(|_| "Id de torrent demasiado grande.".to_string())?;
    if before.contains(&engine_id) {
        return Err("Ese torrent ya está en la cola.".into());
    }
    let mut details = added.details;
    details.id = Some(id);
    if details.stats.is_none() {
        if let Ok(stats) = api.api_stats_v1(torrent_id(engine_id)) {
            details.stats = Some(stats);
        }
    }
    let mut item = map_item(details);
    item.engine_id = engine_id;
    fill_torrent_files(&api, &mut item);
    hide_extra_files(&item);
    Ok(item)
}

fn existing_engine_ids(api: &Api) -> HashSet<u32> {
    api.api_torrent_list_ext(ApiTorrentListOpts { with_stats: false })
        .torrents
        .into_iter()
        .filter_map(|torrent| torrent.id.map(|id| id as u32))
        .collect()
}

fn reload_torrent_item(api: &Api, id: u32) -> Result<DownloadItem, String> {
    let mut item = api
        .api_torrent_list_ext(ApiTorrentListOpts { with_stats: true })
        .torrents
        .into_iter()
        .find(|torrent| torrent.id.map(|value| value as u32) == Some(id))
        .map(map_item)
        .ok_or_else(|| "No encuentro ese torrent.".to_string())?;
    fill_torrent_files(api, &mut item);
    Ok(item)
}

async fn start_if_needed(api: &Api, id: u32) -> Result<(), String> {
    if let Err(err) = api.api_torrent_action_start(torrent_id(id)).await {
        let msg = err.to_string();
        if !msg.to_ascii_lowercase().contains("already live") {
            return Err(msg);
        }
    }
    Ok(())
}

async fn discard_staged_torrent(state: &AppState, id: u32, output_dir: &str) {
    if let Ok(api) = require_api(state).await {
        if api.api_torrent_action_delete(torrent_id(id)).await.is_err() {
            let _ = api.api_torrent_action_forget(torrent_id(id)).await;
        }
    }
    remove_empty_dir(output_dir);
}

fn remove_empty_dir(path: &str) {
    let path = Path::new(path.trim());
    if path.as_os_str().is_empty() {
        return;
    }
    let Ok(mut entries) = std::fs::read_dir(path) else {
        return;
    };
    if entries.next().is_none() {
        let _ = std::fs::remove_dir(path);
    }
}

async fn prepare_still_uses(state: &AppState, engine_id: u32) -> bool {
    let hub = state.downloads.lock().await;
    hub.prepares
        .values()
        .any(|job| job.engine_id == Some(engine_id))
}

async fn adopt_selected_files(
    state: &AppState,
    source: &str,
    output_dir: &str,
    only: &[usize],
    info_hash: Option<&str>,
    start: bool,
) -> Result<DownloadItem, String> {
    if let Some(hash) = info_hash.filter(|hash| !hash.is_empty()) {
        if let Some(existing) = find_torrent_by_hash(state, hash).await? {
            let api = require_api(state).await?;
            let set: HashSet<usize> = only.iter().copied().collect();
            wait_and_update_only_files(&api, existing.engine_id, &set).await?;
            if start {
                start_if_needed(&api, existing.engine_id).await?;
            }
            return reload_torrent_item(&api, existing.engine_id);
        }
    }
    let mut item = stage_torrent_add(
        state,
        source,
        output_dir.to_string(),
        Some(only.to_vec()),
        start,
    )
    .await?;
    if start {
        let api = require_api(state).await?;
        start_if_needed(&api, item.engine_id).await?;
        item = reload_torrent_item(&api, item.engine_id).unwrap_or(item);
    }
    Ok(item)
}

async fn find_torrent_by_hash(
    state: &AppState,
    hash: &str,
) -> Result<Option<DownloadItem>, String> {
    let api = require_api(state).await?;
    let mut found = api
        .api_torrent_list_ext(ApiTorrentListOpts { with_stats: true })
        .torrents
        .into_iter()
        .find(|torrent| torrent.info_hash.eq_ignore_ascii_case(hash))
        .map(map_item);
    if let Some(item) = found.as_mut() {
        fill_torrent_files(&api, item);
    }
    Ok(found)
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
    let listed = list_torrent_files(&api, &source, &output_folder).await?;
    let title = opts
        .sub_folder
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .filter(|name| is_strong_title(name))
        .unwrap_or_else(|| listed.name.clone());
    let folder = paths::titled_dir(Path::new(&output_folder), &title);
    let folder_str = folder.to_string_lossy().into_owned();
    let only = selected_file_indexes(&listed.files, &opts);
    let should_run = !opts.start_paused || opts.auto_start;
    let mut item = stage_torrent_add(state, &source, folder_str, only, should_run).await?;
    if should_run {
        start_if_needed(&api, item.engine_id).await?;
        item = reload_torrent_item(&api, item.engine_id).unwrap_or(item);
    }
    if tracks::wants_mode(&opts.extract_audio) || tracks::wants_mode(&opts.extract_subtitles) {
        let mut hub = state.downloads.lock().await;
        hub.remember_extract(
            &item.info_hash,
            &opts.extract_audio,
            &opts.extract_subtitles,
            &opts.extract_audio_quality,
        );
        apply_extract(&mut item, &hub.extracts);
    }
    Ok(item)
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
    // Reanudar un torrent al que le faltan archivos es pedir que se vuelvan a bajar.
    if let Some(hash) = info_hash_of(&api, id) {
        let mut hub = state.downloads.lock().await;
        if hub.completed.get(&hash).is_some_and(|rec| !rec.missing.is_empty()) {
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
    let api = require_api(&state).await?;
    let hash = info_hash_of(&api, id);
    stop_extract(&state, hash.as_deref()).await;
    api.api_torrent_action_forget(torrent_id(id))
        .await
        .map_err(|e| e.to_string())?;
    if let Some(hash) = hash {
        let mut hub = state.downloads.lock().await;
        hub.forget_extract(&hash);
        hub.missing_paused.remove(&hash);
        if hub.completed.remove(&hash).is_some() {
            hub.save_completed();
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn torrent_delete(state: State<'_, AppState>, id: u32) -> Result<(), String> {
    let api = require_api(&state).await?;
    let hash = info_hash_of(&api, id);
    let output_dir = reload_torrent_item(&api, id)
        .map(|item| item.output_dir)
        .unwrap_or_default();
    stop_extract(&state, hash.as_deref()).await;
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

fn remove_app_leftovers(output_dir: &Path, download_dir: &Path, extracted: &[String]) {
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

fn paths_equal(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Borra las carpetas vacías de `dir` de abajo arriba, `dir` incluida si acaba vacía.
fn prune_empty_dirs(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    let mut empty = true;
    for entry in entries.flatten() {
        let path = entry.path();
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if !(is_dir && prune_empty_dirs(&path)) {
            empty = false;
        }
    }
    empty && std::fs::remove_dir(dir).is_ok()
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocateResult {
    pub moved: u32,
    pub missing: u32,
}

/// Busca en `dir` los archivos que faltan (mismo nombre y tamaño) y los deja en su sitio.
#[tauri::command]
pub async fn torrent_locate_files(
    state: State<'_, AppState>,
    id: u32,
    dir: String,
) -> Result<LocateResult, String> {
    let api = require_api(&state).await?;
    let hash = info_hash_of(&api, id).ok_or_else(|| "No encuentro ese torrent.".to_string())?;
    let (output_dir, wanted) = {
        let hub = state.downloads.lock().await;
        let rec = hub
            .completed
            .get(&hash)
            .ok_or_else(|| "A este torrent no le falta nada.".to_string())?;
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

fn collect_files(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    if depth > 8 || out.len() >= 50_000 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(t) if t.is_dir() => collect_files(&path, depth + 1, out),
            Ok(t) if t.is_file() => out.push(path),
            _ => {}
        }
    }
}

/// Corta la extracción y espera a que ffmpeg suelte el vídeo antes de borrarlo.
async fn stop_extract(state: &AppState, hash: Option<&str>) {
    let Some(hash) = hash else {
        return;
    };
    let control = state.downloads.lock().await.extract_control(hash);
    if let Some(control) = control {
        control.cancel();
        control.wait_idle(Duration::from_secs(5)).await;
    }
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
            "El inicio del archivo todavía no basta para leer las pistas de dentro.".into()
        } else {
            err
        }
    })
}

async fn prefetch_container_header(
    api: &Api,
    engine_id: u32,
    file_index: u32,
    path: &str,
) -> Result<(), String> {
    let mut stream = api
        .api_stream(TorrentIdOrHash::Id(engine_id as usize), file_index as usize)
        .await
        .map_err(|err| format!("{err:#}"))?;
    let mut buf = vec![0u8; 1024 * 1024];
    let read_header = async {
        let mut got = 0usize;
        while got < 32 * 1024 * 1024 {
            if probe::container_header_ready(path) {
                return Ok(());
            }
            let n = stream
                .read(&mut buf)
                .await
                .map_err(|err| format!("No se pudo leer el inicio del archivo: {err}"))?;
            if n == 0 {
                break;
            }
            got += n;
            if probe::container_header_ready(path) {
                return Ok(());
            }
        }
        Err("El inicio del archivo no trae una cabecera legible.".into())
    };
    match tokio::time::timeout(Duration::from_secs(45), read_header).await {
        Ok(result) => result,
        Err(_) => Err(
            "Sigo esperando el inicio del archivo para ver las pistas de dentro. Si está en pausa, reanúdalo."
                .into(),
        ),
    }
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
        return Err("Elige un formato de audio o de subtítulos.".into());
    }
    let api = require_api(&state).await?;
    let mut item = api
        .api_torrent_list_ext(ApiTorrentListOpts { with_stats: true })
        .torrents
        .into_iter()
        .find(|t| t.id.map(|i| i as u32) == Some(id))
        .map(map_item)
        .ok_or_else(|| "No encuentro ese torrent.".to_string())?;
    {
        let mut hub = state.downloads.lock().await;
        if !hub.remember_extract(
            &item.info_hash,
            &extract_audio,
            &extract_subtitles,
            extract_audio_quality.as_deref().unwrap_or("alta"),
        ) {
            return Err("Ya se están sacando las pistas de esta descarga; espera a que termine.".into());
        }
        apply_extract(&mut item, &hub.extracts);
    }
    fill_torrent_files(&api, &mut item);
    if !download_fully_complete(&item) {
        return Err(
            "Espera a que la descarga termine al 100% antes de extraer o descomprimir.".into(),
        );
    }
    kick_archive_jobs(&app, std::slice::from_ref(&item)).await;
    kick_pending_extracts(&app, std::slice::from_ref(&item)).await;
    Ok(item)
}

fn info_hash_of(api: &Api, id: u32) -> Option<String> {
    api.api_torrent_list_ext(ApiTorrentListOpts { with_stats: false })
        .torrents
        .into_iter()
        .find(|t| t.id.map(|i| i as u32) == Some(id))
        .map(|t| t.info_hash)
}

fn item_is_finished(item: &DownloadItem) -> bool {
    download_fully_complete(item)
}

fn download_fully_complete(item: &DownloadItem) -> bool {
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
fn track_completion(hub: &mut DownloadHub, item: &mut DownloadItem) -> bool {
    if item.kind != "torrent" || item.info_hash.is_empty() || item.output_dir.trim().is_empty() {
        return false;
    }
    let hash = item.info_hash.clone();
    let complete = download_fully_complete(item);
    let mut changed = false;
    let mut flagged = false;
    if let Some(rec) = hub.completed.get_mut(&hash) {
        let missing = missing_names(&rec.output_dir, &rec.files, |name| {
            item.files.iter().any(|f| f.included && f.name == name)
        });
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
    item.error = Some(format!(
        "Archivos no encontrados: {}{}. Devuélvelos a su carpeta o usa «Buscar archivos»; \
         «Reanudar» los volvería a descargar.",
        shown.join(", "),
        if more > 0 {
            format!(" y {more} más")
        } else {
            String::new()
        }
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

fn defer_extract_until_complete(hub: &mut DownloadHub, item: &DownloadItem) {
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

fn file_looks_complete(item: &DownloadItem, file: &DownloadFile) -> bool {
    download_fully_complete(item) && (file.length == 0 || file.downloaded >= file.length)
}

fn video_paths_for(item: &DownloadItem) -> Vec<PathBuf> {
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
    if item_is_finished(item) {
        for path in scan_output_files(Path::new(&item.output_dir)) {
            if seen.insert(path.clone()) {
                files.push((path, None));
            }
        }
    }
    files
}

fn scan_output_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    scan_output_files_inner(root, 0, &mut out);
    out
}

fn scan_output_files_inner(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    if depth > 6 || out.len() >= 400 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || name.starts_with(".godconv-") {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            if is_sample_file(&name) {
                continue;
            }
            scan_output_files_inner(&path, depth + 1, out);
        } else if meta.is_file() {
            out.push(path);
        }
    }
}

pub(crate) async fn kick_archive_jobs(app: &AppHandle, items: &[DownloadItem]) {
    let mut jobs = Vec::new();
    if let Some(state) = app.try_state::<AppState>() {
        let mut hub = state.downloads.lock().await;
        for item in items {
            if !download_fully_complete(item) {
                continue;
            }
            let dest = PathBuf::from(&item.output_dir);
            let remove_archive = item.kind != "torrent";
            for (path, expected) in completed_download_files(item) {
                if !archives::is_archive_path(&path) {
                    continue;
                }
                let key = path.to_string_lossy().into_owned();
                if hub.unpacking.contains(&key) {
                    continue;
                }
                if hub.was_unpacked(&path) && output_has_video(&dest) {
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
                Err(err) => Some(format!("La descompresión se interrumpió: {err}")),
            };
            let retry = unpack_err
                .as_ref()
                .is_some_and(|err| err.contains("aún no está completo"));
            let unpacked_ok = unpack_err.is_none();
            if let Some(state) = app.try_state::<AppState>() {
                let mut hub = state.downloads.lock().await;
                hub.unpacking
                    .remove(&path_for_key.to_string_lossy().into_owned());
                if unpacked_ok {
                    hub.mark_unpacked(&path_for_key);
                } else if !retry {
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

async fn kick_pending_extracts(app: &AppHandle, items: &[DownloadItem]) {
    let mut to_start = Vec::new();
    if let Some(state) = app.try_state::<AppState>() {
        let mut hub = state.downloads.lock().await;
        for item in items {
            if item.kind != "torrent" {
                continue;
            }
            if !download_fully_complete(item) {
                continue;
            }
            let waiting_archives = completed_download_files(item).iter().any(|(path, _)| {
                archives::is_archive_path(path)
                    && (hub.unpacking.contains(&path.to_string_lossy().into_owned())
                        || (!hub.was_unpacked(path)
                            && !output_has_video(Path::new(&item.output_dir))))
            });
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
            control.set_stage("En cola");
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

async fn missing_ocr_packs(app: &AppHandle, videos: &[PathBuf]) -> Vec<OcrPackOffer> {
    let langs = tracks::pgs_languages(app, videos).await;
    if langs.is_empty() {
        return Vec::new();
    }
    let installed = tauri::async_runtime::spawn_blocking(pgs_ocr::installed_languages)
        .await
        .unwrap_or_default();
    ocr_packs::offers_for(&langs, &installed)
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

/// Tras instalar (o fallar al instalar) paquetes OCR, las extracciones en espera siguen.
pub async fn after_ocr_install(app: &AppHandle, status: &OcrInstallStatus) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    {
        let mut hub = state.downloads.lock().await;
        for cap in &status.installed {
            hub.ocr_declined.remove(cap);
        }
        hub.save_ocr_declined();
        // También los instalados: si Windows no los expone hasta reiniciar, no volver a preguntar.
        hub.ocr_skip
            .extend(status.failed.iter().chain(&status.installed).cloned());
        hub.release_ocr_waits();
    }
    resume_extracts(app).await;
}

async fn resume_extracts(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let Ok(api) = require_api(&state).await else {
        return;
    };
    let mut items: Vec<DownloadItem> = api
        .api_torrent_list_ext(ApiTorrentListOpts { with_stats: true })
        .torrents
        .into_iter()
        .map(map_item)
        .collect();
    for item in &mut items {
        fill_torrent_files(&api, item);
    }
    kick_pending_extracts(app, &items).await;
}

/// Dos extracciones a la vez como máximo: cada una lee vídeos de gigas y el OCR usa todos los núcleos.
static EXTRACT_SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

fn output_has_video(dir: &Path) -> bool {
    scan_output_files(dir)
        .iter()
        .any(|path| probe::is_video_path(path) && !is_sample_file(&path.to_string_lossy()))
}

async fn run_extract_job(
    app: AppHandle,
    item: DownloadItem,
    rec: TorrentExtractRecord,
    control: tracks::ExtractControl,
) {
    control.set_stage("En cola");
    let _permit = EXTRACT_SLOT.acquire().await.ok();
    if control.is_cancelled() {
        return;
    }
    let _active = control.begin();
    control.set_stage("Empezando");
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
        control.set_stage("Comprobando el OCR de los subtítulos");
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
            error: Some("No hay vídeos completos para extraer pistas.".into()),
            cancelled: false,
        }
    } else {
        tracks::extract_tracks_from_videos(&app, &videos, &plan, &control).await
    };
    let suggest = if outcome.ocr_langs.is_empty() {
        Vec::new()
    } else {
        let installed = tauri::async_runtime::spawn_blocking(pgs_ocr::installed_languages)
            .await
            .unwrap_or_default();
        let langs: Vec<Option<String>> = outcome.ocr_langs.iter().cloned().map(Some).collect();
        ocr_packs::offers_for(&langs, &installed)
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
        stored.error = Some("Extracción cancelada.".into());
    } else {
        stored.extracted_files = outcome.files;
        stored.notes = outcome.notes;
        if stored.extracted_files.is_empty() {
            stored.status = "error".into();
            stored.error = outcome.error.or_else(|| {
                Some(if stored.notes.is_empty() {
                    "No había pistas de audio o subtítulos para extraer.".into()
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

async fn start_bt_session(
    download_dir: PathBuf,
    persist_dir: PathBuf,
) -> Result<std::sync::Arc<Session>, String> {
    let mut last_err = None;
    for port in [LISTEN_PORT, 0] {
        match Session::new_with_opts(
            download_dir.clone(),
            bt_session_opts(persist_dir.clone(), port),
        )
        .await
        {
            Ok(session) => return Ok(session),
            Err(err) => last_err = Some(err),
        }
    }
    Err(last_err
        .map(|err| format!("{err:#}"))
        .unwrap_or_else(|| "No se pudo iniciar la sesión torrent.".into()))
}

fn bt_session_opts(persist_dir: PathBuf, port: u16) -> SessionOptions {
    SessionOptions {
        persistence: Some(SessionPersistenceConfig::Json {
            folder: Some(persist_dir),
        }),
        fastresume: true,
        listen: Some(ListenerOptions {
            mode: ListenerMode::TcpAndUtp,
            listen_addr: SocketAddr::from((Ipv6Addr::UNSPECIFIED, port)),
            enable_upnp_port_forwarding: true,
            ..Default::default()
        }),
        connect: Some(ConnectionOptions {
            enable_tcp: true,
            proxy_url: None,
            peer_opts: Some(PeerConnectionOptions {
                connect_timeout: Some(Duration::from_secs(20)),
                read_write_timeout: Some(Duration::from_secs(20)),
                keep_alive_interval: Some(Duration::from_secs(20)),
            }),
        }),
        peer_limit: Some(200),
        client_name_and_version: Some(format!("GodConv {}", env!("CARGO_PKG_VERSION"))),
        ..Default::default()
    }
}

fn fill_torrent_files(api: &Api, item: &mut DownloadItem) {
    if item.files.is_empty() {
        let Ok(details) = api.api_torrent_details(torrent_id(item.engine_id)) else {
            return;
        };
        item.files = details
            .files
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .map(|(index, file)| DownloadFile {
                index: index as u32,
                name: file.name,
                length: file.length,
                included: file.included,
                downloaded: 0,
            })
            .collect();
        if item.total_bytes == 0 {
            item.total_bytes = item.files.iter().map(|file| file.length).sum();
        }
    }
    let finished = item_is_finished(item);
    if let Ok(stats) = api.api_stats_v1(torrent_id(item.engine_id)) {
        for (index, file) in item.files.iter_mut().enumerate() {
            if let Some(got) = stats.file_progress.get(index) {
                file.downloaded = *got;
            }
            if finished || stats.finished {
                file.downloaded = file.downloaded.max(file.length);
            }
        }
    } else if finished {
        for file in &mut item.files {
            file.downloaded = file.downloaded.max(file.length);
        }
    }
}

fn torrent_needs_file_filter(opts: &TorrentDownloadOptions) -> bool {
    opts.skip_samples || !opts.file_filter.eq_ignore_ascii_case("all")
}

fn is_initializing_only_files_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("initializing") || lower.contains("not resolved")
}

async fn wait_and_update_only_files(
    api: &Api,
    id: u32,
    only_files: &HashSet<usize>,
) -> Result<(), String> {
    if let Ok(handle) = api.mgr_handle(torrent_id(id)) {
        let _ = handle.wait_until_initialized().await;
    }
    let mut last_err = None;
    for _ in 0..80 {
        match api
            .api_torrent_action_update_only_files(torrent_id(id), only_files)
            .await
        {
            Ok(_) => {
                if let Ok(item) = reload_torrent_item(api, id) {
                    hide_extra_files(&item);
                }
                return Ok(());
            }
            Err(err) => {
                let msg = err.to_string();
                if !is_initializing_only_files_error(&msg) {
                    return Err(msg);
                }
                last_err = Some(msg);
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
    }
    Err(last_err.unwrap_or_else(|| {
        "El torrent sigue preparando los archivos. Prueba otra vez en un momento.".into()
    }))
}

fn matches_file_filter(name: &str, filter: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    match filter.to_ascii_lowercase().as_str() {
        "video" => {
            VIDEO_EXTS.iter().any(|ext| lower.ends_with(ext))
                || archives::is_archive_set_path(Path::new(&lower))
        }
        "audio" => AUDIO_EXTS.iter().any(|ext| lower.ends_with(ext)),
        _ => true,
    }
}

fn is_subtitle_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SUB_EXTS.iter().any(|ext| lower.ends_with(ext))
}

fn is_sample_file(name: &str) -> bool {
    let lower = name.replace('\\', "/").to_ascii_lowercase();
    if lower
        .split('/')
        .any(|part| part == "sample" || part == "samples" || part == "proof")
    {
        return true;
    }
    let file = lower.rsplit('/').next().unwrap_or(&lower);
    file.starts_with("sample.")
        || file.contains(".sample.")
        || file.contains("-sample.")
        || file.contains("_sample.")
        || file.contains(" sample.")
}

#[cfg(test)]
mod tests {
    use super::{
        is_sample_file, looks_like_infohash, looks_like_torrent_source, matches_file_filter,
    };

    #[test]
    fn infohash_detection() {
        assert!(looks_like_infohash(
            "cab507494d02ebb1178b38f2e9d7be299c86b862"
        ));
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

    #[test]
    fn torrent_title_from_magnet_and_bytes() {
        assert_eq!(
            super::guess_torrent_title("magnet:?xt=urn:btih:abc&dn=Mi%20Serie"),
            "Mi Serie"
        );
        let bytes = b"d4:infod4:name5:Helloee";
        assert_eq!(super::torrent_info_name(bytes).as_deref(), Some("Hello"));
    }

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
        };
        assert!(!super::download_fully_complete(&item));
        item.status = "seeding".into();
        item.percent = 100.0;
        item.downloaded_bytes = item.total_bytes;
        item.files[0].downloaded = item.files[0].length;
        assert!(super::download_fully_complete(&item));
    }

    #[test]
    fn torrent_file_filter_skips_samples_and_keeps_video() {
        assert!(is_sample_file("Sample/clip.mkv"));
        assert!(is_sample_file("Movie-sample.mkv"));
        assert!(!is_sample_file("Interstellar.mkv"));
        assert!(matches_file_filter("film.mkv", "video"));
        assert!(matches_file_filter("pack.part1.rar", "video"));
        assert!(matches_file_filter("pack.part2.rar", "video"));
        assert!(matches_file_filter("pack.part1.rev", "video"));
        assert!(!matches_file_filter("ost.flac", "video"));
        assert!(matches_file_filter("ost.flac", "audio"));
    }
}
