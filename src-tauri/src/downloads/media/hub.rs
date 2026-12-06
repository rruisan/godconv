use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use crate::downloads::media::source::display_name_from_url;
use crate::downloads::model::{DownloadFile, DownloadItem, MediaDownloadOptions};
use tauri_plugin_shell::process::CommandChild;
use tokio::sync::Semaphore;

pub struct MediaHub {
    pub(super) next_id: u32,
    pub(super) jobs: HashMap<u32, Arc<MediaHandle>>,
    pub(super) gate: Arc<Semaphore>,
}

pub struct MediaHandle {
    pub cancelled: Arc<AtomicBool>,
    pub child: Arc<Mutex<Option<CommandChild>>>,
    pub state: tokio::sync::Mutex<MediaJobState>,
}

/// Avance dentro del vídeo en curso: cada pista (vídeo, audio) recorre 0-100 por separado.
#[derive(Default)]
pub(super) struct ItemProgress {
    pub(super) stream: u32,
    pub(super) streams: u32,
    pub(super) last_percent: f32,
    /// Porcentaje global al lanzar yt-dlp (al reanudar no es 0): base del cálculo del tiempo restante.
    pub(super) base_percent: f32,
}

pub struct MediaJobState {
    pub id: u32,
    pub url: String,
    pub name: String,
    pub status: String,
    pub percent: f32,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub down_speed: u64,
    pub eta_secs: Option<u64>,
    pub error: Option<String>,
    pub output_dir: String,
    pub files: Vec<DownloadFile>,
    pub options: MediaDownloadOptions,
    /// Qué está haciendo ahora el paso de subtítulos por IA (se muestra en la tabla).
    pub(super) stage: Option<String>,
    pub(super) playlist_index: u32,
    pub(super) playlist_count: u32,
    pub(super) item: ItemProgress,
}

impl MediaHub {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            jobs: HashMap::new(),
            gate: Arc::new(Semaphore::new(2)),
        }
    }
}

impl MediaJobState {
    pub(super) fn to_item(&self) -> DownloadItem {
        DownloadItem {
            id: format!("media:{}", self.id),
            kind: "media".into(),
            engine_id: self.id,
            name: if self.name.trim().is_empty() {
                display_name_from_url(&self.url)
            } else {
                self.name.clone()
            },
            info_hash: String::new(),
            source: self.url.clone(),
            status: self.status.clone(),
            percent: self.percent,
            downloaded_bytes: self.downloaded_bytes,
            total_bytes: self.total_bytes,
            uploaded_bytes: 0,
            down_speed: self.down_speed,
            up_speed: 0,
            eta_secs: self.eta_secs,
            error: self.error.clone(),
            output_dir: self.output_dir.clone(),
            files: self.files.clone(),
            peers_live: 0,
            peers_connecting: 0,
            peers_seen: 0,
            media_options: Some(self.options.clone()),
            extract_audio: "none".into(),
            extract_subtitles: "none".into(),
            extract_audio_quality: "alta".into(),
            extract_status: None,
            extract_error: None,
            extracted_files: Vec::new(),
            extract_stage: self.stage.clone(),
            extract_video: None,
            extract_videos: None,
            extract_step_percent: None,
            extract_notes: Vec::new(),
            extract_ocr_offer: Vec::new(),
            extract_ocr_suggest: Vec::new(),
            integrity: None,
        }
    }
}
