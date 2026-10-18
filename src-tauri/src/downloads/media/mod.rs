//! Descargas de vídeo y audio de plataformas web con yt-dlp.

pub mod commands;

mod ai_subs;
mod hub;
mod jobs;
mod persist;
mod recovery;
mod source;
mod ytdlp;

pub use hub::MediaHub;
pub use jobs::{add, snapshot_items};
pub use persist::initialize;
pub use source::is_media_url;
