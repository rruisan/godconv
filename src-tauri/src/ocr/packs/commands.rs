use serde::Serialize;
use tauri::AppHandle;

use crate::ocr;
use crate::ocr::packs::catalog::{offers_for, OcrPackOffer, PACKS};
use crate::ocr::packs::detect::bitmap_sub_language;
use crate::ocr::packs::installer::{install_blocking, reboot_pending};
use crate::ocr::packs::status::{
    current_status, update_status, OcrInstallStatus, INSTALL_DIR, STATUS,
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrPrecheck {
    pub reboot_pending: bool,
}

#[tauri::command]
pub async fn ocr_packs_precheck() -> OcrPrecheck {
    OcrPrecheck {
        reboot_pending: tauri::async_runtime::spawn_blocking(reboot_pending)
            .await
            .unwrap_or(false),
    }
}

#[tauri::command]
pub fn ocr_packs_cancel() -> Result<(), String> {
    let dir = INSTALL_DIR.lock().ok().and_then(|dir| dir.clone());
    let Some(dir) = dir else {
        return Ok(());
    };
    update_status(|s| s.cancelled = true);
    std::fs::write(dir.join("cancel"), b"1")
        .map_err(|err| tr!("No se pudo cancelar: {err}", "Could not cancel: {err}"))
}

#[tauri::command]
pub fn ocr_packs_status() -> OcrInstallStatus {
    current_status()
}

#[tauri::command]
pub async fn ocr_packs_install(app: AppHandle, capabilities: Vec<String>) -> Result<(), String> {
    tracing::info!(?capabilities, "instalación de paquetes OCR");
    let mut caps: Vec<&'static (&str, &str, &str)> = Vec::new();
    for cap in &capabilities {
        let pack = PACKS
            .iter()
            .find(|(_, c, _)| c.eq_ignore_ascii_case(cap))
            .ok_or_else(|| {
                tr!(
                    "Windows no ofrece OCR para «{cap}».",
                    "Windows doesn't offer OCR for “{cap}”."
                )
            })?;
        if !caps.contains(&pack) {
            caps.push(pack);
        }
    }
    if caps.is_empty() {
        return Err(tr_str!(
            "No hay paquetes que instalar.",
            "There are no packs to install."
        )
        .into());
    }
    {
        let mut slot = STATUS
            .lock()
            .map_err(|_| tr_str!("Estado interno bloqueado", "Internal state locked"))?;
        if slot.as_ref().is_some_and(|s| s.running) {
            return Err(tr_str!(
                "Ya se están instalando paquetes de OCR.",
                "OCR packs are already being installed."
            )
            .into());
        }
        *slot = Some(OcrInstallStatus {
            running: true,
            total: caps.len(),
            ..Default::default()
        });
    }
    tauri::async_runtime::spawn(async move {
        let outcome = tauri::async_runtime::spawn_blocking(move || install_blocking(&caps)).await;
        if let Err(err) = outcome {
            update_status(|s| {
                s.errors.push(tr!(
                    "El instalador se interrumpió: {err}",
                    "The installer was interrupted: {err}"
                ))
            });
        }
        update_status(|s| {
            s.running = false;
            s.finished = true;
            s.current = None;
        });
        crate::downloads::after_ocr_install(&app, &current_status()).await;
    });
    Ok(())
}

/// Para la pestaña de conversión: paquetes que faltan para los PGS de esos archivos.
#[tauri::command]
pub async fn ocr_packs_for_files(
    app: AppHandle,
    paths: Vec<String>,
) -> Result<Vec<OcrPackOffer>, String> {
    let mut langs = Vec::new();
    for path in &paths {
        langs.push(bitmap_sub_language(&app, path).await);
    }
    let installed = tauri::async_runtime::spawn_blocking(ocr::installed_languages)
        .await
        .unwrap_or_default();
    Ok(offers_for(&langs, &installed))
}
