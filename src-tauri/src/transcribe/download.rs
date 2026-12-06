//! Descarga HTTP a disco con progreso, reanudación y cancelación.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use reqwest::header::RANGE;
use tokio::io::AsyncWriteExt;

const REPORT_EVERY: Duration = Duration::from_millis(300);

/// Baja `url` a `dest` (vía `dest.part`). `on_bytes(hechos, total)`; total 0 si se ignora.
pub(super) async fn download_file(
    url: &str,
    dest: &Path,
    cancelled: &AtomicBool,
    mut on_bytes: impl FnMut(u64, u64),
) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|e| {
            let parent = parent.display();
            tr!(
                "No se pudo crear {parent}: {e}",
                "Could not create {parent}: {e}"
            )
        })?;
    }
    let mut part_name = dest.file_name().unwrap_or_default().to_os_string();
    part_name.push(".part");
    let part = dest.with_file_name(part_name);
    let existing = tokio::fs::metadata(&part)
        .await
        .map(|m| m.len())
        .unwrap_or(0);

    let client = reqwest::Client::builder()
        .user_agent("GodConv")
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;
    let mut request = client.get(url);
    if existing > 0 {
        request = request.header(RANGE, format!("bytes={existing}-"));
    }
    let response = request.send().await.map_err(|e| {
        tr!(
            "Sin conexión para descargar {url}: {e}",
            "No connection to download {url}: {e}"
        )
    })?;
    let status = response.status();
    if status.as_u16() == 416 && existing > 0 {
        // Ya estaba completo.
        return tokio::fs::rename(&part, dest)
            .await
            .map_err(|e| e.to_string());
    }
    if !status.is_success() {
        return Err(tr!("{url} respondió {status}", "{url} responded {status}"));
    }
    let resume = status.as_u16() == 206 && existing > 0;
    let mut done = if resume { existing } else { 0 };
    let total = response.content_length().map_or(0, |len| len + done);

    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(resume)
        .truncate(!resume)
        .open(&part)
        .await
        .map_err(|e| {
            let part = part.display();
            tr!(
                "No se pudo escribir {part}: {e}",
                "Could not write {part}: {e}"
            )
        })?;

    let mut stream = response.bytes_stream();
    let mut last_report = Instant::now();
    while let Some(chunk) = stream.next().await {
        if cancelled.load(Ordering::SeqCst) {
            return Err("Cancelado".into());
        }
        let chunk =
            chunk.map_err(|e| tr!("Se cortó la descarga: {e}", "The download was cut off: {e}"))?;
        file.write_all(&chunk).await.map_err(|e| {
            tr!(
                "No se pudo escribir en disco: {e}",
                "Could not write to disk: {e}"
            )
        })?;
        done += chunk.len() as u64;
        if last_report.elapsed() >= REPORT_EVERY {
            last_report = Instant::now();
            on_bytes(done, total);
        }
    }
    file.flush().await.map_err(|e| e.to_string())?;
    drop(file);
    if total > 0 && done != total {
        return Err(tr_str!(
            "La descarga quedó incompleta; se reanudará al reintentar.",
            "The download is incomplete; it will resume on retry."
        )
        .into());
    }
    on_bytes(done, total);
    tokio::fs::rename(&part, dest)
        .await
        .map_err(|e| e.to_string())
}
