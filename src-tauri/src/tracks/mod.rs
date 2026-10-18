//! Extracción de pistas de audio y subtítulos de vídeos ya descargados
//! (copia directa, recodificación, conversión de texto u OCR de PGS).

mod codecs;
mod control;
mod files;
mod job;
mod languages;
mod naming;
mod notes;
mod plan;
mod runner;
#[cfg(test)]
mod tests;
mod throttle;

pub use control::ExtractControl;
pub use files::torrent_file_path;
pub use languages::pgs_languages;
pub use plan::{normalize_mode, wants_mode, ExtractPlan};
pub use runner::{extract_tracks_from_videos, ExtractOutcome};
