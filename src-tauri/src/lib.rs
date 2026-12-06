//! Backend de GodConv. La organización por dominios y capas está descrita en
//! `src-tauri/ARCHITECTURE.md`.

#[macro_use]
mod i18n;

mod app;
mod archives;
mod convert;
mod downloads;
mod formats;
mod infra;
mod integrity;
mod ocr;
mod probe;
mod shared;
mod tracks;
mod transcribe;
mod updates;

pub use app::run;
