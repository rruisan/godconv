//! Transcripción local de voz a subtítulos con whisper.cpp (GPU CUDA si hay NVIDIA) y, si se
//! pide, separación de hablantes con sherpa-onnx (CPU).
//!
//! Ni los motores ni los modelos viajan con la app: se descargan la primera vez que hacen falta
//! (`ensure_installed`, `ensure_speakers_installed`) y se guardan en los datos locales de la
//! app. `transcribe` convierte un vídeo en subtítulos con ffmpeg + whisper-cli (+ sherpa-onnx).

mod diarize;
mod download;
mod install;
mod layout;
mod process;
mod run;
mod speakers;
mod words;

pub use install::{ensure_installed, ensure_speakers_installed};
pub use run::{transcribe, Phase, Request, Transcript};
pub use speakers::{Marks, Speakers};
