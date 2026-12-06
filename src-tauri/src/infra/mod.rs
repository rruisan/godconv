//! Integración con los binarios externos (sidecars de ffmpeg, ffprobe, yt-dlp y 7-Zip) y con el
//! sistema (en qué disco vive cada archivo).

pub mod disk;
pub mod ffmpeg;
pub mod log;
pub mod sidecar;
pub mod throttle;
