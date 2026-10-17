use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Instant;

use tauri::{AppHandle, Manager};
use tauri_plugin_shell::process::CommandEvent;

use crate::downloads::media::hub::{MediaHandle, MediaJobState};
use crate::downloads::media::jobs::kill_job;
use crate::downloads::media::recovery::{looks_like_file_lock_error, recover_locked_output};
use crate::downloads::media::ytdlp::args::{
    ytdlp_extra_args, ytdlp_output_template, ytdlp_selection_args, ytdlp_subtitle_args,
    ytdlp_thumbnail_args,
};
use crate::downloads::media::ytdlp::progress::{
    parse_download_progress, parse_playlist_item, ProgressLine,
};
use crate::downloads::model::DownloadFile;
use crate::infra::sidecar;
use crate::shared::paths;

const TITLE_PREFIX: &str = "GODCONV:TITLE:";
const FILE_PREFIX: &str = "GODCONV:FILE:";

fn cache_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .app_cache_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("godconv-cache"))
        .join("yt-dlp")
}

pub(crate) async fn download_with_ytdlp(
    app: &AppHandle,
    handle: &MediaHandle,
) -> Result<(), String> {
    let (url, output_dir, options) = {
        let snap = handle.state.lock().await;
        (
            snap.url.clone(),
            snap.output_dir.clone(),
            snap.options.clone(),
        )
    };

    let cache = cache_dir(app);
    let _ = std::fs::create_dir_all(&cache);

    let mut args = vec![
        "--ignore-config".into(),
        "--no-colors".into(),
        "--newline".into(),
        "--no-mtime".into(),
        "--encoding".into(),
        "utf-8".into(),
        "--retries".into(),
        "5".into(),
        "--file-access-retries".into(),
        "8".into(),
        "--retry-sleep".into(),
        "file_access:2".into(),
        "--concurrent-fragments".into(),
        "4".into(),
        "--cache-dir".into(),
        cache.to_string_lossy().into_owned(),
        "--paths".into(),
        output_dir.clone(),
        "--output".into(),
        ytdlp_output_template(options.playlist).into(),
        "--print".into(),
        format!("before_dl:{TITLE_PREFIX}%(title)s"),
        "--print".into(),
        format!("after_move:{FILE_PREFIX}%(filepath)s"),
        "--embed-metadata".into(),
        "--progress".into(),
    ];

    #[cfg(windows)]
    args.push("--windows-filenames".into());

    if options.playlist {
        args.push("--yes-playlist".into());
    } else {
        args.push("--no-playlist".into());
    }

    let ffmpeg_bin = sidecar::resolve_bin_path("ffmpeg");
    let has_ffmpeg = ffmpeg_bin.is_some();
    if let Some(ffmpeg_bin) = ffmpeg_bin {
        args.push("--ffmpeg-location".into());
        args.push(ffmpeg_bin.to_string_lossy().into_owned());
    }
    args.extend(ytdlp_selection_args(&options, has_ffmpeg));
    args.extend(ytdlp_subtitle_args(&options, has_ffmpeg));
    args.extend(ytdlp_thumbnail_args(&options, has_ffmpeg));
    args.extend(ytdlp_extra_args(&options, has_ffmpeg));

    args.push("--".into());
    args.push(url);

    let cmd = sidecar::sidecar_or_path(app, "yt-dlp").map_err(|e| missing_ytdlp(&e))?;
    let (mut rx, child) = cmd
        .args(args)
        .spawn()
        .map_err(|e| missing_ytdlp(&e.to_string()))?;

    if let Ok(mut slot) = handle.child.lock() {
        *slot = Some(child);
    }

    let mut stderr_buf = String::new();
    let started = Instant::now();

    while let Some(event) = rx.recv().await {
        if handle.cancelled.load(Ordering::SeqCst) {
            kill_job(handle);
            return Err("Cancelado".into());
        }
        match event {
            CommandEvent::Stdout(bytes) | CommandEvent::Stderr(bytes) => {
                let chunk = String::from_utf8_lossy(&bytes);
                stderr_buf.push_str(&chunk);
                if stderr_buf.len() > 32_000 {
                    let drain = stderr_buf.len() - 24_000;
                    stderr_buf.drain(..drain);
                }
                for line in chunk.lines() {
                    apply_ytdlp_line(handle, line.trim(), started).await;
                }
            }
            CommandEvent::Terminated(payload) => {
                kill_job(handle);
                if handle.cancelled.load(Ordering::SeqCst) {
                    return Err("Cancelado".into());
                }
                return finalize_ytdlp_result(handle, payload.code.unwrap_or(1), &stderr_buf).await;
            }
            CommandEvent::Error(err) => {
                kill_job(handle);
                return Err(err);
            }
            _ => {}
        }
    }

    kill_job(handle);
    if handle.cancelled.load(Ordering::SeqCst) {
        return Err("Cancelado".into());
    }
    finalize_ytdlp_result(handle, 1, &stderr_buf).await
}

async fn finalize_ytdlp_result(
    handle: &MediaHandle,
    code: i32,
    stderr: &str,
) -> Result<(), String> {
    if code == 0 {
        return Ok(());
    }
    if looks_like_file_lock_error(stderr) && recover_locked_output(handle, stderr).await {
        return Ok(());
    }
    Err(useful_ytdlp_error(stderr))
}

async fn apply_ytdlp_line(handle: &MediaHandle, line: &str, started: Instant) {
    if line.is_empty() {
        return;
    }

    if let Some(title) = line.strip_prefix(TITLE_PREFIX) {
        let title = title.trim();
        if !title.is_empty() {
            let mut snap = handle.state.lock().await;
            snap.name = title.to_string();
        }
        return;
    }
    if let Some(path) = line.strip_prefix(FILE_PREFIX) {
        remember_file(handle, path.trim()).await;
        return;
    }

    if let Some(rest) = line.strip_prefix("[download]") {
        let rest = rest.trim();
        if let Some(dest) = rest.strip_prefix("Destination:") {
            remember_file(handle, dest.trim()).await;
            let mut snap = handle.state.lock().await;
            if snap.status == "checking" || snap.status == "queued" {
                snap.status = "downloading".into();
            }
            return;
        }
        if let Some((index, count)) = parse_playlist_item(rest) {
            let mut snap = handle.state.lock().await;
            snap.playlist_index = index;
            snap.playlist_count = count;
            snap.status = "downloading".into();
            return;
        }
        if let Some(progress) = parse_download_progress(rest) {
            let mut snap = handle.state.lock().await;
            snap.status = "downloading".into();
            apply_progress(&mut snap, progress, started);
            return;
        }
    }

    if line.contains("[Merger]") || line.contains("[ExtractAudio]") || line.contains("[Fixup") {
        let mut snap = handle.state.lock().await;
        snap.status = "downloading".into();
        snap.down_speed = 0;
        if snap.percent >= 99.0 {
            snap.percent = 99.0;
        }
        if let Some(path) = line.split(" into ").nth(1) {
            remember_file_sync(&mut snap, path.trim_matches(|c| c == '"' || c == ' '));
        }
    }
}

fn apply_progress(snap: &mut MediaJobState, progress: ProgressLine, started: Instant) {
    let file_percent = progress.percent.clamp(0.0, 100.0);
    if snap.playlist_count > 1 && snap.playlist_index > 0 {
        let done = (snap.playlist_index.saturating_sub(1) as f32) + (file_percent / 100.0);
        snap.percent = ((done / snap.playlist_count as f32) * 100.0).clamp(0.0, 99.5);
    } else {
        snap.percent = file_percent.min(99.5);
    }
    if let Some(total) = progress.total_bytes {
        snap.total_bytes = if snap.playlist_count > 1 {
            total.saturating_mul(snap.playlist_count as u64)
        } else {
            total
        };
        snap.downloaded_bytes = ((file_percent as f64 / 100.0) * total as f64).round() as u64;
        if snap.playlist_count > 1 && snap.playlist_index > 1 {
            snap.downloaded_bytes = snap
                .downloaded_bytes
                .saturating_add(total.saturating_mul((snap.playlist_index - 1) as u64));
        }
    } else if file_percent > 0.0 {
        snap.downloaded_bytes = snap
            .total_bytes
            .saturating_mul(file_percent as u64)
            .saturating_div(100);
    }
    snap.down_speed = progress.speed.unwrap_or(0);
    snap.eta_secs = progress.eta_secs.or_else(|| {
        if snap.percent > 1.0 {
            let elapsed = started.elapsed().as_secs();
            if elapsed > 0 {
                Some((elapsed as f32 * (100.0 - snap.percent) / snap.percent).max(0.0) as u64)
            } else {
                None
            }
        } else {
            None
        }
    });
    if let Some(last) = snap.files.last_mut() {
        if let Some(total) = progress.total_bytes {
            last.length = total;
        }
    }
}

pub(crate) async fn remember_file(handle: &MediaHandle, path: &str) {
    let mut snap = handle.state.lock().await;
    remember_file_sync(&mut snap, path);
}

fn remember_file_sync(snap: &mut MediaJobState, path: &str) {
    let trimmed = path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return;
    }
    let full = PathBuf::from(trimmed);
    if let Some(parent) = full.parent() {
        if !parent.as_os_str().is_empty() {
            let current = PathBuf::from(&snap.output_dir);
            if paths::is_within(&current, parent) && parent != current.as_path() {
                snap.output_dir = parent.to_string_lossy().into_owned();
            }
        }
    }
    let name = full
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| trimmed.to_string());
    if snap
        .files
        .iter()
        .any(|f| f.name == name || f.name == trimmed)
    {
        return;
    }
    let index = snap.files.len() as u32;
    snap.files.push(DownloadFile {
        index,
        name,
        length: 0,
        included: true,
        downloaded: 0,
    });
    if snap.name.starts_with("http://") || snap.name.starts_with("https://") {
        snap.name = Path::new(trimmed)
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or(snap.name.clone());
    }
}

fn missing_ytdlp(err: &str) -> String {
    format!("No se pudo ejecutar yt-dlp. Ejecuta: npm run fetch-ytdlp\n{err}")
}

fn useful_ytdlp_error(stderr: &str) -> String {
    let error_line = stderr
        .lines()
        .map(str::trim)
        .rev()
        .find(|line| {
            let lower = line.to_ascii_lowercase();
            lower.starts_with("error:")
                || lower.contains("unable to extract")
                || lower.contains("unsupported url")
                || lower.contains("video unavailable")
                || lower.contains("private video")
                || lower.contains("sign in to confirm")
                || lower.contains("http error")
        })
        .map(|line| line.strip_prefix("ERROR:").unwrap_or(line).trim());

    if let Some(line) = error_line {
        let lower = line.to_ascii_lowercase();
        if lower.contains("sign in to confirm") || lower.contains("not a bot") {
            return "YouTube pidió confirmar que no eres un bot. Prueba de nuevo más tarde.".into();
        }
        if lower.contains("unsupported url") {
            return "Esa URL no es de una plataforma de vídeo reconocida.".into();
        }
        return line.to_string();
    }

    stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .last()
        .unwrap_or("yt-dlp falló sin un mensaje claro")
        .to_string()
}
