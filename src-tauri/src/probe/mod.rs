//! Análisis de archivos multimedia con ffprobe: tipo, duración y pistas.

pub mod commands;

mod extensions;
mod model;
mod parse;
mod service;

pub use commands::probe_media_streams;
pub use extensions::{ext_of, is_audio_path, is_video_path};
pub use model::{MediaStreamInfo, ProbeResult, TrackInfo};
pub(crate) use service::container_header_ready;
pub use service::{probe_path, probe_tracks};
