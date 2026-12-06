use crate::app::AppState;
use crate::downloads::media::jobs::{delete, forget, pause, start};
use tauri::AppHandle;

#[tauri::command]
pub async fn media_pause(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    id: u32,
) -> Result<(), String> {
    pause(&app, &state, id).await
}

#[tauri::command]
pub async fn media_start(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    id: u32,
) -> Result<(), String> {
    start(app, &state, id).await
}

#[tauri::command]
pub async fn media_forget(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    id: u32,
) -> Result<(), String> {
    state
        .downloads
        .lock()
        .await
        .forget_integrity(&format!("media:{id}|"));
    forget(app, &state, id).await
}

#[tauri::command]
pub async fn media_delete(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    id: u32,
) -> Result<(), String> {
    state
        .downloads
        .lock()
        .await
        .forget_integrity(&format!("media:{id}|"));
    delete(app, &state, id).await
}
