//! Descargas: torrents (librqbit) y vídeos web (yt-dlp), con su posprocesado
//! (descomprimir y extraer pistas) cuando terminan.

pub mod commands;
pub mod media;
pub mod torrent;

mod completion;
mod config;
mod files;
mod hub;
mod init;
mod model;
mod postprocess;

pub use hub::DownloadHub;
pub use init::initialize;
pub use postprocess::ocr_gate::after_ocr_install;
