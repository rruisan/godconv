use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::Mutex;

/// La última actualización encontrada, lista para instalar.
#[derive(Default)]
pub struct PendingUpdate(Mutex<Option<Update>>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    version: String,
    current_version: String,
    notes: Option<String>,
    /// Segundos desde 1970 (UTC).
    published_at: Option<i64>,
}

#[derive(Clone, Serialize)]
#[serde(tag = "event", content = "data", rename_all = "camelCase")]
pub enum InstallEvent {
    #[serde(rename_all = "camelCase")]
    Progress { downloaded: u64, total: Option<u64> },
    /// Descargado y verificado: se cierra la app y arranca el instalador.
    Installing,
}

#[tauri::command]
pub async fn update_check(
    app: AppHandle,
    pending: State<'_, PendingUpdate>,
) -> Result<Option<UpdateInfo>, String> {
    let exit_app = app.clone();
    let updater = app
        .updater_builder()
        .on_before_exit(move || {
            super::children::terminate_all();
            exit_app.cleanup_before_exit();
        })
        .build()
        .map_err(|e| {
            tr!(
                "No se pudo preparar el actualizador: {e}",
                "Could not set up the updater: {e}"
            )
        })?;
    let found = updater.check().await.map_err(|e| {
        tracing::warn!("comprobando actualizaciones: {e}");
        tr!(
            "No se pudo comprobar si hay versión nueva: {e}",
            "Could not check for a new version: {e}"
        )
    })?;
    let info = found.as_ref().map(|update| UpdateInfo {
        version: update.version.clone(),
        current_version: update.current_version.clone(),
        notes: update.body.clone().filter(|notes| !notes.trim().is_empty()),
        published_at: update.date.map(|date| date.unix_timestamp()),
    });
    match &info {
        Some(info) => tracing::info!(version = %info.version, "hay versión nueva"),
        None => tracing::info!("GodConv está al día"),
    }
    *pending.0.lock().await = found;
    Ok(info)
}

#[tauri::command]
pub async fn update_install(
    pending: State<'_, PendingUpdate>,
    on_event: Channel<InstallEvent>,
) -> Result<(), String> {
    let update = pending.0.lock().await.clone().ok_or_else(|| {
        tr_str!(
            "No hay ninguna actualización pendiente.",
            "There is no pending update."
        )
        .to_string()
    })?;
    tracing::info!(version = %update.version, "descargando actualización");
    let progress = on_event.clone();
    let mut downloaded = 0u64;
    update
        .download_and_install(
            |chunk, total| {
                downloaded += chunk as u64;
                let _ = progress.send(InstallEvent::Progress { downloaded, total });
            },
            || {
                tracing::info!("actualización descargada y verificada; se instala");
                let _ = on_event.send(InstallEvent::Installing);
            },
        )
        .await
        .map_err(|e| {
            tracing::warn!("instalando actualización: {e}");
            tr!(
                "No se pudo instalar la actualización: {e}",
                "Could not install the update: {e}"
            )
        })
}
