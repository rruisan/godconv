//! Raíz de composición: plugins, estado compartido, arranque y registro de comandos.

mod state;

pub use state::AppState;

use crate::{convert, downloads, i18n, integrity, ocr, probe, updates};
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(AppState::new())
        .manage(updates::PendingUpdate::default())
        .setup(|app| {
            let log_dir = crate::infra::log::init(app.handle());
            tracing::info!(
                dir = %log_dir.display(),
                version = env!("CARGO_PKG_VERSION"),
                "GodConv arrancado"
            );
            i18n::init(app.handle());
            if let Ok(dir) = app.path().app_data_dir() {
                let _ = std::fs::create_dir_all(&dir);
                integrity::init_cache(&dir);
            }
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                downloads::initialize(handle.clone()).await;
                downloads::media::initialize(handle).await;
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            probe::commands::probe_paths,
            convert::commands::start_jobs,
            convert::commands::cancel_job,
            downloads::commands::downloads_snapshot,
            downloads::commands::downloads_set_dir,
            downloads::commands::downloads_set_auto_verify,
            downloads::torrent::commands::torrent_locate_files,
            downloads::commands::downloads_add,
            downloads::torrent::commands::torrent_add,
            downloads::torrent::commands::torrent_prepare,
            downloads::torrent::commands::torrent_prepare_status,
            downloads::torrent::commands::torrent_prepare_cancel,
            downloads::torrent::commands::torrent_commit,
            downloads::torrent::commands::torrent_pause,
            downloads::torrent::commands::torrent_start,
            downloads::torrent::commands::torrent_forget,
            downloads::torrent::commands::torrent_delete,
            downloads::torrent::commands::torrent_set_files,
            downloads::torrent::commands::torrent_extract_tracks,
            downloads::commands::download_file_tracks,
            downloads::commands::downloads_ocr_decline,
            downloads::commands::downloads_verify,
            downloads::commands::downloads_verify_cancel,
            ocr::packs::commands::ocr_packs_status,
            ocr::packs::commands::ocr_packs_install,
            ocr::packs::commands::ocr_packs_for_files,
            ocr::packs::commands::ocr_packs_precheck,
            ocr::packs::commands::ocr_packs_cancel,
            probe::commands::probe_media_streams,
            downloads::media::commands::media_pause,
            downloads::media::commands::media_start,
            downloads::media::commands::media_forget,
            downloads::media::commands::media_delete,
            integrity::commands::integrity_check,
            integrity::commands::integrity_cancel,
            crate::infra::log::client_log,
            updates::commands::update_check,
            updates::commands::update_install,
            i18n::commands::i18n_language,
            i18n::commands::i18n_set_language,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
