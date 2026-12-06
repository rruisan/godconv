use crate::app::AppState;
use crate::downloads::completion::{load_completed, missing_names, save_completed};
use crate::downloads::config::{
    app_data_dir, load_auto_verify, load_download_dir, persist_folder, COMPLETE_FILE, EXTRACT_FILE,
    INTEGRITY_FILE, UNPACKED_FILE,
};
use crate::downloads::torrent::layout::hide_loaded_torrents;
use crate::downloads::torrent::session::start_bt_session;
use librqbit::api::Api;
use tauri::{AppHandle, Manager};

pub async fn initialize(app: AppHandle) {
    let download_dir = load_download_dir(&app);
    tracing::info!(dir = %download_dir.display(), "carpeta de descargas");
    let persist_dir = persist_folder(&app);
    let extract_path = app_data_dir(&app).join(EXTRACT_FILE);
    let unpacked_path = app_data_dir(&app).join(UNPACKED_FILE);
    let integrity_path = app_data_dir(&app).join(INTEGRITY_FILE);
    let state = app.state::<AppState>();
    state.downloads.lock().await.auto_verify = load_auto_verify(&app);
    if let Err(err) = std::fs::create_dir_all(&download_dir) {
        let mut hub = state.downloads.lock().await;
        hub.download_dir = download_dir;
        hub.extract_path = extract_path.clone();
        hub.unpacked_path = unpacked_path.clone();
        hub.load_extracts();
        hub.load_unpacked();
        hub.load_integrity(integrity_path.clone());
        hub.init_error = Some(tr!(
            "No se pudo crear la carpeta de descargas: {err}",
            "Couldn't create the downloads folder: {err}"
        ));
        return;
    }
    if let Err(err) = std::fs::create_dir_all(&persist_dir) {
        let mut hub = state.downloads.lock().await;
        hub.download_dir = download_dir;
        hub.extract_path = extract_path.clone();
        hub.unpacked_path = unpacked_path.clone();
        hub.load_extracts();
        hub.load_unpacked();
        hub.load_integrity(integrity_path.clone());
        hub.init_error = Some(tr!(
            "No se pudo crear la carpeta de sesión: {err}",
            "Couldn't create the session folder: {err}"
        ));
        return;
    }

    // Antes de arrancar el motor: al iniciarse recrea los archivos que faltan y ya no se vería.
    let completed_path = app_data_dir(&app).join(COMPLETE_FILE);
    let mut completed = load_completed(&completed_path);
    for rec in completed.values_mut() {
        rec.missing = missing_names(&rec.output_dir, &rec.files, |_| true);
    }
    save_completed(&completed_path, &completed);

    let result = start_bt_session(download_dir.clone(), persist_dir).await;
    let mut hub = state.downloads.lock().await;
    hub.completed = completed;
    hub.completed_path = completed_path;
    hub.download_dir = download_dir;
    hub.extract_path = extract_path;
    hub.unpacked_path = unpacked_path;
    hub.load_extracts();
    hub.load_unpacked();
    hub.load_integrity(integrity_path);
    match result {
        Ok(session) => {
            tracing::info!("sesión de torrent lista");
            let api = Api::new(session, None);
            hub.api = Some(api.clone());
            drop(hub);
            hide_loaded_torrents(&api);
        }
        Err(err) => {
            tracing::error!(error = %err, "no se pudo iniciar la sesión de torrent");
            hub.init_error = Some(err);
        }
    }
}
