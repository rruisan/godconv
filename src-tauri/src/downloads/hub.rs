//! Estado de las descargas que vive en `AppState`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use crate::downloads::completion::CompletedRecord;
use crate::downloads::postprocess::records::TorrentExtractRecord;
use crate::downloads::torrent::prepare::TorrentPrepare;
use librqbit::api::Api;

pub struct DownloadHub {
    pub api: Option<Api>,
    pub download_dir: PathBuf,
    pub init_error: Option<String>,
    pub(super) extracts: HashMap<String, TorrentExtractRecord>,
    pub(super) extract_path: PathBuf,
    pub(super) unpacked: HashSet<String>,
    pub(super) unpacked_path: PathBuf,
    pub(super) unpacking: HashSet<String>,
    /// Comprimidos que fallaron en esta sesión: no se reintentan solos (cada intento extrae todo
    /// otra vez) hasta reiniciar o hasta que el usuario pida la extracción.
    pub(super) unpack_failed: HashSet<String>,
    /// Torrents añadidos que aún esperan el diálogo de selección.
    pub(super) staged: HashSet<u32>,
    pub(super) prepares: HashMap<String, TorrentPrepare>,
    /// Paquetes OCR que el usuario dijo que no quiere instalar.
    pub(super) ocr_declined: HashSet<String>,
    /// Paquetes OCR que fallaron en esta sesión; no se vuelven a pedir hasta reiniciar.
    pub(super) ocr_skip: HashSet<String>,
    /// Torrents que se vieron completos y dónde estaban sus archivos.
    pub(super) completed: HashMap<String, CompletedRecord>,
    pub(super) completed_path: PathBuf,
    /// Torrents con archivos que faltan que ya se pausaron para que no se vuelvan a bajar.
    pub(super) missing_paused: HashSet<String>,
    /// Último escaneo de comprimidos de cada descarga completa (por id): huella y cuándo.
    pub(super) archive_scans: HashMap<String, (String, Instant)>,
    /// Última comprobación de archivos que faltan de cada torrent completo.
    pub(super) missing_scans: HashMap<String, Instant>,
    /// Comprobaciones de integridad de cada descarga (por `integrity_key`).
    pub(super) integrity: HashMap<String, crate::downloads::model::DownloadIntegrity>,
    pub(super) integrity_path: PathBuf,
    /// Trabajos de comprobación vivos.
    pub(super) integrity_controls:
        HashMap<String, crate::downloads::postprocess::verify::VerifyControl>,
    /// Primera vez con la comprobación: lo ya descargado no se revisa solo (se ofrece).
    pub(super) integrity_bootstrap: bool,
    /// Nivel de la comprobación automática al terminar; `None` = solo a mano.
    pub(super) auto_verify: Option<crate::integrity::Depth>,
}

impl DownloadHub {
    pub fn new() -> Self {
        Self {
            api: None,
            download_dir: PathBuf::new(),
            init_error: None,
            extracts: HashMap::new(),
            extract_path: PathBuf::new(),
            unpacked: HashSet::new(),
            unpacked_path: PathBuf::new(),
            unpacking: HashSet::new(),
            unpack_failed: HashSet::new(),
            staged: HashSet::new(),
            prepares: HashMap::new(),
            ocr_declined: HashSet::new(),
            ocr_skip: HashSet::new(),
            completed: HashMap::new(),
            completed_path: PathBuf::new(),
            missing_paused: HashSet::new(),
            archive_scans: HashMap::new(),
            missing_scans: HashMap::new(),
            integrity: HashMap::new(),
            integrity_path: PathBuf::new(),
            integrity_controls: HashMap::new(),
            integrity_bootstrap: false,
            auto_verify: Some(crate::integrity::Depth::Standard),
        }
    }
}
