//! Lo que pasa cuando una descarga termina: descomprimir y extraer pistas
//! (esperando, si hace falta, a que el usuario decida sobre los paquetes OCR).

pub(super) mod extract;
pub(super) mod ocr_gate;
pub(super) mod records;
mod scan;
pub(super) mod unpack;
pub(crate) mod verify;
