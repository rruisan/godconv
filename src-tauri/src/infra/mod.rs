//! Integración con los binarios externos (sidecars de ffmpeg, ffprobe y yt-dlp) y con el
//! sistema (en qué disco vive cada archivo).

pub mod disk;
pub mod ffmpeg;
pub mod log;
pub mod sidecar;
pub mod throttle;
