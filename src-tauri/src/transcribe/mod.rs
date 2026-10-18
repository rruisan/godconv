//! Transcripción local de voz a subtítulos con whisper.cpp (GPU CUDA si hay NVIDIA).
//!
//! El motor y el modelo no viajan con la app: se descargan la primera vez que hacen falta
//! (`ensure_installed`) y se guardan en los datos locales de la app. `run` convierte un
//! vídeo en un `.srt` con ffmpeg + whisper-cli.

mod download;
mod install;
mod layout;
mod run;

pub use install::ensure_installed;
pub use run::{transcribe_to_srt, Transcript};
