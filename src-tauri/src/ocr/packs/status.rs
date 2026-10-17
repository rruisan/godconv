//! Estado de la instalación en curso, compartido con la interfaz.

use std::path::PathBuf;
use std::sync::Mutex;

use serde::Serialize;

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OcrInstallStatus {
    pub running: bool,
    pub finished: bool,
    pub total: usize,
    pub done: usize,
    pub current: Option<String>,
    /// Capacidades que quedaron instaladas.
    pub installed: Vec<String>,
    /// Capacidades que no se pudieron instalar.
    pub failed: Vec<String>,
    pub errors: Vec<String>,
    /// El usuario rechazó el aviso de permisos de Windows.
    pub denied: bool,
    pub restart_needed: bool,
    /// Descarga del paquete en curso según Windows Update (0–100).
    pub percent: Option<u32>,
    /// Bytes que Windows Update lleva bajados / en total para el paquete en curso.
    pub bytes_done: Option<u64>,
    pub bytes_total: Option<u64>,
    /// Segundos que lleva el paquete en curso.
    pub elapsed_secs: u64,
    /// Windows Update dejó de avanzar y se abortó.
    pub stalled: bool,
    pub cancelled: bool,
    pub reboot_pending: bool,
}

pub(super) static STATUS: Mutex<Option<OcrInstallStatus>> = Mutex::new(None);
/// Carpeta del instalador en marcha; ahí se deja el aviso de cancelación.
pub(super) static INSTALL_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

pub(super) fn update_status(f: impl FnOnce(&mut OcrInstallStatus)) {
    if let Ok(mut slot) = STATUS.lock() {
        f(slot.get_or_insert_with(OcrInstallStatus::default));
    }
}

pub(super) fn current_status() -> OcrInstallStatus {
    STATUS
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
        .unwrap_or_default()
}
