//! Tipos que viajan a la interfaz y peticiones que llegan de ella.

use serde::{Deserialize, Serialize};

use crate::integrity::{Depth, IntegrityReport, Verdict};
use crate::ocr::packs::OcrPackOffer;
use crate::tracks;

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
    /// De dónde salen los subtítulos: `download` (la web), `fallback` (la web y, si falta, Whisper
    /// local) o `local` (solo Whisper, sin pedirlos a la web).
    #[serde(default = "default_sub_source")]
    pub sub_source: String,
    /// `fast`, `balanced` o `precise`. Solo aplica si `sub_source` no es `download`.
    #[serde(default = "default_transcribe_quality")]
    pub transcribe_quality: String,
    /// Cómo se marca quién habla en lo que genera Whisper: `off`, `label` (`[Hablante 1] …` al
    /// cambiar de voz) o `dash` (guion de diálogo).
    #[serde(default = "default_speaker_marks")]
    pub speaker_marks: String,
    /// `auto` o cuántas personas hablan (`2`, `3`…). Saberlo afina mucho la separación.
    #[serde(default = "default_speaker_count")]
    pub speaker_count: String,
}

fn default_sub_source() -> String {
    "download".into()
}

fn default_transcribe_quality() -> String {
    "precise".into()
}

fn default_speaker_marks() -> String {
    "off".into()
}

fn default_speaker_count() -> String {
    "auto".into()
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
            sub_source: default_sub_source(),
            transcribe_quality: default_transcribe_quality(),
            speaker_marks: default_speaker_marks(),
            speaker_count: default_speaker_count(),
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

pub(super) fn extract_none() -> String {
    "none".into()
}

fn default_file_filter() -> String {
    "all".into()
}

pub(super) fn default_extract_quality() -> String {
    "alta".into()
}

pub(super) fn de_extract_mode<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<String, D::Error> {
    let value = serde_json::Value::deserialize(deserializer).unwrap_or(serde_json::Value::Null);
    Ok(match value {
        serde_json::Value::Bool(true) => "original".into(),
        serde_json::Value::Bool(false) | serde_json::Value::Null => "none".into(),
        serde_json::Value::String(s) => tracks::normalize_mode(&s),
        _ => "none".into(),
    })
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
    /// Comprobación de integridad de lo descargado (piezas del torrent y archivos).
    pub integrity: Option<DownloadIntegrity>,
}

/// Resultado de volver a leer todas las piezas del torrent.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PieceSummary {
    pub checked: u32,
    pub bad: u32,
    pub unverifiable: u32,
    #[serde(default)]
    pub bad_files: Vec<(String, u32)>,
}

/// Estado de la comprobación de integridad de una descarga.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadIntegrity {
    pub key: String,
    /// `idle` (sin pedir), `pending`, `checking`, `repairing`, `done` o `error`.
    pub status: String,
    #[serde(default)]
    pub depth: Depth,
    pub verdict: Option<Verdict>,
    pub summary: Option<String>,
    /// `pieces` o `media` mientras comprueba.
    #[serde(default)]
    pub phase: Option<String>,
    #[serde(default)]
    pub stage: Option<String>,
    #[serde(default)]
    pub percent: Option<u32>,
    /// Archivo en curso y total.
    #[serde(default)]
    pub current: Option<u32>,
    #[serde(default)]
    pub total: Option<u32>,
    pub pieces: Option<PieceSummary>,
    /// Reparaciones ya hechas (se vuelven a bajar las piezas malas).
    #[serde(default)]
    pub repairs: u32,
    #[serde(default)]
    pub files: Vec<IntegrityReport>,
    pub checked_at: Option<u64>,
    pub error: Option<String>,
    /// Pedida a mano: no se usa la caché.
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadSessionInfo {
    pub ready: bool,
    pub error: Option<String>,
    pub download_dir: String,
    /// Nivel de la comprobación automática (`off`, `quick`, `standard`, `thorough`).
    pub auto_verify: String,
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

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocateResult {
    pub moved: u32,
    pub missing: u32,
}
