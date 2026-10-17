//! Paquetes de OCR de Windows ("Language.OCR~~~xx-XX~0.0.1.0"): cuáles faltan
//! y su instalación con permisos de administrador desde la propia app.

pub mod commands;

mod catalog;
mod detect;
mod installer;
mod scripts;
mod status;

pub use catalog::{is_installable, offers_for, OcrPackOffer};
pub use detect::bitmap_sub_language;
pub use status::OcrInstallStatus;
