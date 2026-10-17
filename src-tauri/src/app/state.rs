use crate::convert::ConvertQueue;
use crate::downloads::media::MediaHub;
use crate::downloads::DownloadHub;

/// Estado que Tauri comparte entre comandos; cada dominio guarda aquí el suyo.
pub struct AppState {
    pub convert: ConvertQueue,
    pub downloads: tokio::sync::Mutex<DownloadHub>,
    pub media: tokio::sync::Mutex<MediaHub>,
}

impl AppState {
    pub(super) fn new() -> Self {
        Self {
            convert: ConvertQueue::new(),
            downloads: tokio::sync::Mutex::new(DownloadHub::new()),
            media: tokio::sync::Mutex::new(MediaHub::new()),
        }
    }
}
