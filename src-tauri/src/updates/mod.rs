//! Actualizaciones desde las Releases de GitHub: un `latest.json` con la última versión y
//! la firma del instalador, que el plugin updater de Tauri comprueba con la clave
//! pública de `tauri.conf.json` antes de instalar nada.
//!
//! La comprobación y la instalación pasan por estos comandos y no por la API JS del
//! plugin para poder cerrar antes los procesos hijos (ffmpeg, yt-dlp, 7-Zip): si siguen
//! vivos, el instalador no puede sobrescribir sus ejecutables.

mod children;
pub mod commands;

pub use commands::PendingUpdate;
