//! Conversión de archivos locales (audio y subtítulos) en cola, con progreso y cancelación.

pub mod commands;

mod audio_job;
mod ffmpeg_run;
mod job;
mod model;
mod output;
mod progress;
mod queue;
mod subtitle_job;

pub use queue::ConvertQueue;
