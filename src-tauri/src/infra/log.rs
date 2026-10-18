//! Registro de auditoría. Cada evento sale por la consola y por un archivo diario
//! en la carpeta de logs de la app (`godconv.log.AAAA-MM-DD`).
//!
//! El nivel por defecto es `info`. `RUST_LOG=debug` añade el progreso línea a línea
//! de yt-dlp, ffmpeg y Whisper.

use std::path::PathBuf;

use tauri::{AppHandle, Manager};
use tracing_subscriber::fmt::time::UtcTime;
use tracing_subscriber::prelude::*;
use tracing_subscriber::{fmt, EnvFilter};

/// Arranca el registro. Se puede llamar una sola vez; las siguientes no hacen nada.
pub fn init(app: &AppHandle) -> PathBuf {
    let dir = app
        .path()
        .app_log_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("godconv-logs"));
    let _ = std::fs::create_dir_all(&dir);

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let timer = UtcTime::rfc_3339();
    let console = fmt::layer()
        .with_timer(timer.clone())
        .with_ansi(true)
        .with_target(true)
        .with_writer(std::io::stderr);
    let appender = tracing_appender::rolling::daily(&dir, "godconv.log");
    let (writer, guard) = tracing_appender::non_blocking(appender);
    // El guard tiene que vivir todo el proceso: si se suelta, el archivo se queda a medias.
    Box::leak(Box::new(guard));
    let file = fmt::layer()
        .with_timer(timer)
        .with_ansi(false)
        .with_target(true)
        .with_writer(writer);

    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(console)
        .with(file)
        .try_init();
    dir
}

/// Línea que llega de un proceso externo. El progreso va a `debug` para no llenar
/// el registro; errores, avisos y el resto quedan en el archivo y en la consola.
pub fn process_line(tool: &str, line: &str) {
    let line = line.trim();
    if line.is_empty() {
        return;
    }
    let lower = line.to_ascii_lowercase();
    if lower.contains("error:") || lower.starts_with("error") {
        tracing::error!(target: "process", tool, "{line}");
    } else if lower.contains("warning") {
        tracing::warn!(target: "process", tool, "{line}");
    } else if is_progress(line) {
        tracing::debug!(target: "process", tool, "{line}");
    } else {
        tracing::info!(target: "process", tool, "{line}");
    }
}

pub fn process_start(tool: &str, args: &[String]) {
    let mut joined = args.join(" ");
    if joined.chars().count() > 4_000 {
        joined = joined.chars().take(4_000).collect();
        joined.push('…');
    }
    tracing::info!(target: "process", tool, args = %joined, "proceso iniciado");
}

pub fn process_end(tool: &str, code: Option<i32>) {
    match code {
        Some(0) => tracing::info!(target: "process", tool, code = 0, "proceso terminado"),
        Some(code) => {
            tracing::error!(target: "process", tool, code, "proceso terminado con error")
        }
        None => tracing::warn!(target: "process", tool, "proceso interrumpido"),
    }
}

fn is_progress(line: &str) -> bool {
    let line = line.trim_start();
    (line.starts_with("[download]") && line.contains('%'))
        || line.starts_with("frame=")
        || line.starts_with("out_time")
        || line.starts_with("progress=")
        || line.starts_with("bitrate=")
        || line.starts_with("total_size=")
        || line.starts_with("speed=")
        || line.contains("whisper_print_progress_callback")
}

/// Lo que escribe la interfaz. El texto se recorta para que un fallo no llene el disco.
#[tauri::command]
pub fn client_log(level: String, message: String) {
    let message: String = message.chars().take(4_000).collect();
    match level.to_ascii_lowercase().as_str() {
        "error" => tracing::error!(target: "ui", "{message}"),
        "warn" | "warning" => tracing::warn!(target: "ui", "{message}"),
        "debug" => tracing::debug!(target: "ui", "{message}"),
        _ => tracing::info!(target: "ui", "{message}"),
    }
}
