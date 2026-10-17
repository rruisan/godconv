//! OCR de subtítulos de imagen (PGS) con el reconocedor de Windows y gestión
//! de sus paquetes de idioma.

pub mod packs;

mod engine;
mod language;
mod pgs_decode;
mod pipeline;
mod text_fix;

pub use engine::installed_languages;
pub use language::{
    bcp47_for_iso, has_engine_for, language_from_hint, resolve_language, OcrLanguage,
};
pub use pipeline::{ocr_sup_to_cues, BASE_PERCENT, STAGE_DECODE};
