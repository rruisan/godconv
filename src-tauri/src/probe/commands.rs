use crate::infra::sidecar::run_capture;
use crate::probe::model::{MediaStreamInfo, ProbeResult};
use crate::probe::parse::streams_from_ffprobe;
use crate::probe::service::{container_header_ready, probe_path};
use tauri::AppHandle;

#[tauri::command]
pub async fn probe_paths(app: AppHandle, paths: Vec<String>) -> Result<Vec<ProbeResult>, String> {
    let mut out = Vec::with_capacity(paths.len());
    for path in paths {
        out.push(probe_path(&app, &path).await);
    }
    Ok(out)
}

#[tauri::command]
pub async fn probe_media_streams(
    app: AppHandle,
    path: String,
) -> Result<Vec<MediaStreamInfo>, String> {
    if !container_header_ready(&path) {
        return Ok(Vec::new());
    }
    let args = vec![
        "-v".into(),
        "error".into(),
        "-print_format".into(),
        "json".into(),
        "-show_streams".into(),
        path,
    ];
    let (stdout, stderr, code) = run_capture(&app, "ffprobe", args).await?;
    let streams = streams_from_ffprobe(&stdout);
    if !streams.is_empty() {
        return Ok(streams);
    }
    if code != 0 || stdout.is_empty() {
        let err = String::from_utf8_lossy(&stderr).trim().to_string();
        return Err(if err.is_empty() {
            tr!(
                "No se pudieron leer las pistas.",
                "Couldn't read the tracks."
            )
        } else {
            err
        });
    }
    Ok(streams)
}
