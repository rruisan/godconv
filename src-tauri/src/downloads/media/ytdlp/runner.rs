use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Instant;

use tauri::{AppHandle, Manager};
use tauri_plugin_shell::process::CommandEvent;

use crate::downloads::media::hub::{MediaHandle, MediaJobState};
use crate::downloads::media::jobs::kill_job;
use crate::downloads::media::recovery::{looks_like_file_lock_error, recover_locked_output};
use crate::downloads::media::ytdlp::args::{
    wants_subs_with_video, ytdlp_extra_args, ytdlp_output_template, ytdlp_selection_args,
    ytdlp_subs_only_args, ytdlp_subtitle_args, ytdlp_thumbnail_args,
};
use crate::downloads::media::ytdlp::captions::{download_youtube_captions, is_youtube_url};
use crate::downloads::media::ytdlp::progress::{
    parse_download_progress, parse_playlist_item, ProgressLine,
};
use crate::downloads::model::DownloadFile;
use crate::infra::sidecar;
use crate::shared::paths;

const TITLE_PREFIX: &str = "GODCONV:TITLE:";
const FILE_PREFIX: &str = "GODCONV:FILE:";
const ITEM_PREFIX: &str = "GODCONV:ITEM:";

fn cache_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .app_cache_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("godconv-cache"))
        .join("yt-dlp")
}

/// Registro de vídeos completados de una descarga (uno por descarga y enlace).
pub(crate) fn archive_path(app: &AppHandle, id: u32, url: &str) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut hasher);
    cache_dir(app)
        .join("archives")
        .join(format!("{id}-{:08x}.txt", hasher.finish() as u32))
}

pub(crate) async fn download_with_ytdlp(
    app: &AppHandle,
    handle: &MediaHandle,
) -> Result<Option<String>, String> {
    let note = run_ytdlp(app, handle, false).await?;
    if handle.cancelled.load(Ordering::SeqCst) {
        return Err("Cancelado".into());
    }
    let sub_note = if fetch_captions_with_media(handle).await {
        download_youtube_captions(app, handle).await?
    } else {
        None
    };
    Ok(merge_notes(note, sub_note))
}

/// Pasada extra que solo baja subtítulos (sin tocar los vídeos ya descargados).
pub(crate) async fn download_subtitles_only(
    app: &AppHandle,
    handle: &MediaHandle,
) -> Result<(), String> {
    let youtube = {
        let snap = handle.state.lock().await;
        is_youtube_url(&snap.url)
    };
    if youtube {
        // En YouTube `--write-subs` pide la pista `variant=gemini` y acaba en 429.
        return download_youtube_captions(app, handle).await.map(|_| ());
    }
    run_ytdlp(app, handle, true).await.map(|_| ())
}

async fn fetch_captions_with_media(handle: &MediaHandle) -> bool {
    let snap = handle.state.lock().await;
    let mode = snap.options.subtitles.trim().to_ascii_lowercase();
    is_youtube_url(&snap.url)
        && wants_subs_with_video(&snap.options)
        && !mode.is_empty()
        && mode != "none"
}

fn merge_notes(left: Option<String>, right: Option<String>) -> Option<String> {
    match (left, right) {
        (Some(left), Some(right)) => Some(format!("{left} {right}")),
        (Some(left), None) => Some(left),
        (None, Some(right)) => Some(right),
        (None, None) => None,
    }
}

async fn run_ytdlp(
    app: &AppHandle,
    handle: &MediaHandle,
    subs_only: bool,
) -> Result<Option<String>, String> {
    let (id, url, output_dir, options) = {
        let snap = handle.state.lock().await;
        (
            snap.id,
            snap.url.clone(),
            snap.output_dir.clone(),
            snap.options.clone(),
        )
    };

    let cache = cache_dir(app);
    let _ = std::fs::create_dir_all(&cache);
    if !subs_only {
        // yt-dlp no crea la carpeta del registro: si falta, acaba con Errno 2
        // después de bajar el archivo.
        let archive = archive_path(app, id, &url);
        if let Some(parent) = archive.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                tr!(
                    "No se pudo crear la carpeta de registro: {e}",
                    "Couldn't create the archive folder: {e}"
                )
            })?;
        }
        // Un registro vacío es válido. Sin el archivo, yt-dlp abre la ruta al terminar
        // y responde Errno 2 aunque el audio ya se haya bajado.
        if !archive.exists() {
            std::fs::File::create(&archive).map_err(|e| {
                tr!(
                    "No se pudo crear el registro de la descarga: {e}",
                    "Couldn't create the download archive: {e}"
                )
            })?;
        }
    }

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
    ];
    if !subs_only {
        // Registro de lo ya descargado y procesado por completo: al reanudar una lista, esos
        // vídeos se saltan en vez de bajarse (y procesarse) otra vez.
        args.extend([
            "--download-archive".into(),
            archive_path(app, id, &url).to_string_lossy().into_owned(),
        ]);
        args.extend([
            "--print".into(),
            format!("before_dl:{TITLE_PREFIX}%(title)s"),
            // `--print` silencia los avisos "Downloading item N of M": el índice se pide aquí.
            "--print".into(),
            format!("before_dl:{ITEM_PREFIX}%(playlist_index|0)s/%(playlist_count,n_entries|0)s"),
            "--print".into(),
            format!("after_move:{FILE_PREFIX}%(filepath)s"),
            "--embed-metadata".into(),
            "--progress".into(),
        ]);
    }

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
    let mut sponsor_note = None;
    let sponsorblock = if subs_only || !options.sponsorblock {
        false
    } else {
        {
            let mut snap = handle.state.lock().await;
            snap.stage = Some(sponsorblock_stage());
        }
        let up = sponsorblock_answers().await;
        if !up {
            tracing::warn!("SponsorBlock no responde; la descarga sigue sin quitar patrocinios");
            sponsor_note = Some(sponsorblock_note());
        }
        up
    };
    {
        let mut snap = handle.state.lock().await;
        snap.stage = None;
        snap.item.streams = if has_ffmpeg && !options.kind.eq_ignore_ascii_case("audio") {
            2
        } else {
            1
        };
        snap.item.base_percent = snap.percent;
    }
    // En YouTube los subtítulos se bajan después, sin `variant=gemini`. Pedirlos aquí
    // responde 429 y no deja ningún archivo.
    let youtube = is_youtube_url(&url);
    if subs_only {
        if !youtube {
            args.extend(ytdlp_subs_only_args(&options, has_ffmpeg));
        }
    } else {
        args.extend(ytdlp_selection_args(&options, has_ffmpeg));
        if !youtube {
            args.extend(ytdlp_subtitle_args(&options, has_ffmpeg));
        }
        args.extend(ytdlp_thumbnail_args(&options, has_ffmpeg));
        args.extend(ytdlp_extra_args(&options, has_ffmpeg, sponsorblock));
    }

    args.push("--".into());
    args.push(url.clone());

    crate::infra::log::process_start("yt-dlp", &args);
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
                    crate::infra::log::process_line("yt-dlp", line);
                    apply_ytdlp_line(handle, line.trim(), started).await;
                }
            }
            CommandEvent::Terminated(payload) => {
                kill_job(handle);
                let code = payload.code.unwrap_or(1);
                if handle.cancelled.load(Ordering::SeqCst) {
                    crate::infra::log::process_end("yt-dlp", None);
                    return Err("Cancelado".into());
                }
                crate::infra::log::process_end("yt-dlp", Some(code));
                return finish_ytdlp(handle, code, &stderr_buf, sponsor_note.clone()).await;
            }
            CommandEvent::Error(err) => {
                kill_job(handle);
                crate::infra::log::process_end("yt-dlp", None);
                tracing::error!(target: "process", tool = "yt-dlp", error = %err, "proceso no pudo leer la salida");
                return Err(err);
            }
            _ => {}
        }
    }

    kill_job(handle);
    if handle.cancelled.load(Ordering::SeqCst) {
        crate::infra::log::process_end("yt-dlp", None);
        return Err("Cancelado".into());
    }
    crate::infra::log::process_end("yt-dlp", Some(1));
    finish_ytdlp(handle, 1, &stderr_buf, sponsor_note).await
}

async fn finish_ytdlp(
    handle: &MediaHandle,
    code: i32,
    stderr: &str,
    sponsor_note: Option<String>,
) -> Result<Option<String>, String> {
    match finalize_ytdlp_result(handle, code, stderr).await {
        Ok(()) => Ok(sponsor_note),
        Err(err) if sponsorblock_blocked(&err) && has_output(handle).await => {
            Ok(Some(sponsor_note.unwrap_or_else(sponsorblock_note)))
        }
        Err(err) => Err(err),
    }
}

async fn has_output(handle: &MediaHandle) -> bool {
    !handle.state.lock().await.files.is_empty()
}

fn sponsorblock_stage() -> String {
    tr!("Consultando SponsorBlock", "Checking SponsorBlock")
}

fn sponsorblock_note() -> String {
    tr!(
        "No se quitaron los patrocinios: SponsorBlock no respondió.",
        "Sponsors weren't removed: SponsorBlock didn't respond."
    )
}

fn sponsorblock_blocked(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("sponsorblock")
        && (lower.contains("unable to communicate")
            || lower.contains("timed out")
            || lower.contains("timeout"))
}

/// Una consulta corta. Si no hay respuesta, no se pide a yt-dlp: sus tres reintentos
/// de 20 s dejan la descarga en «Comprobando» y al final la marcan como error.
async fn sponsorblock_answers() -> bool {
    let Ok(client) = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(4))
        .timeout(std::time::Duration::from_secs(5))
        .build()
    else {
        return false;
    };
    let url = "https://sponsor.ajay.app/api/skipSegments?videoID=dQw4w9WgXcQ&categories=%5B%22sponsor%22%5D";
    match client.get(url).send().await {
        Ok(response) => response.status().as_u16() < 500,
        Err(_) => false,
    }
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
    if line.to_ascii_lowercase().contains("sponsorblock") {
        let mut snap = handle.state.lock().await;
        snap.stage = Some(sponsorblock_stage());
    }

    if let Some(title) = line.strip_prefix(TITLE_PREFIX) {
        let title = title.trim();
        if !title.is_empty() {
            let mut snap = handle.state.lock().await;
            snap.name = title.to_string();
        }
        return;
    }
    if let Some(item) = line.strip_prefix(ITEM_PREFIX) {
        if let Some((index, count)) = parse_item_marker(item) {
            let mut snap = handle.state.lock().await;
            snap.playlist_index = index;
            snap.playlist_count = count;
            snap.item.stream = 0;
            snap.item.last_percent = 0.0;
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

/// `3/20` (índice/total) de la plantilla `ITEM_PREFIX`; sin lista llega `0/0` o `NA`.
fn parse_item_marker(raw: &str) -> Option<(u32, u32)> {
    let (index, count) = raw.trim().split_once('/')?;
    Some((
        index.trim().parse().ok()?,
        count.trim().parse().unwrap_or(0),
    ))
}

fn apply_progress(snap: &mut MediaJobState, progress: ProgressLine, started: Instant) {
    let file_percent = progress.percent.clamp(0.0, 100.0);
    // Una pista nueva (p. ej. el audio tras el vídeo) vuelve a empezar en 0.
    if file_percent + 30.0 < snap.item.last_percent {
        snap.item.stream += 1;
    }
    snap.item.last_percent = file_percent;
    let streams = snap.item.streams.max(1);
    let stream = snap.item.stream.min(streams - 1);
    let item_fraction = (stream as f32 + file_percent / 100.0) / streams as f32;
    let new_percent = if snap.playlist_count > 1 && snap.playlist_index > 0 {
        let done = (snap.playlist_index.saturating_sub(1) as f32) + item_fraction;
        ((done / snap.playlist_count as f32) * 100.0).clamp(0.0, 99.5)
    } else {
        (item_fraction * 100.0).min(99.5)
    };
    // Nunca retrocede dentro de la misma descarga.
    snap.percent = snap.percent.max(new_percent);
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
    // Tiempo restante de TODA la descarga (lista completa): el de yt-dlp es solo el del
    // archivo en curso y se queda como respaldo hasta que hay avance suficiente.
    let gained = snap.percent - snap.item.base_percent;
    let elapsed = started.elapsed().as_secs_f32();
    snap.eta_secs = if gained > 0.5 && elapsed >= 2.0 {
        Some((elapsed * (100.0 - snap.percent) / gained).max(0.0) as u64)
    } else {
        progress.eta_secs
    };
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
    tr!(
        "No se pudo ejecutar yt-dlp. Ejecuta: npm run fetch-ytdlp\n{err}",
        "Couldn't run yt-dlp. Run: npm run fetch-ytdlp\n{err}"
    )
}

fn useful_ytdlp_error(stderr: &str) -> String {
    let error_line = stderr
        .lines()
        .map(str::trim)
        .rev()
        .filter(|line| !line.to_ascii_lowercase().starts_with("warning:"))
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
            return tr!(
                "YouTube pidió confirmar que no eres un bot. Prueba de nuevo más tarde.",
                "YouTube asked to confirm you're not a bot. Try again later."
            );
        }
        if lower.contains("unsupported url") {
            return tr!(
                "Esa URL no es de una plataforma de vídeo reconocida.",
                "That URL isn't from a recognized video platform."
            );
        }
        return line.to_string();
    }

    stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .last()
        .unwrap_or(tr_str!(
            "yt-dlp falló sin un mensaje claro",
            "yt-dlp failed without a clear message"
        ))
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::{apply_progress, parse_item_marker};
    use crate::downloads::media::hub::{ItemProgress, MediaJobState};
    use crate::downloads::media::ytdlp::progress::ProgressLine;
    use crate::downloads::model::MediaDownloadOptions;
    use std::time::Instant;

    fn state(index: u32, count: u32) -> MediaJobState {
        MediaJobState {
            id: 1,
            url: String::new(),
            name: String::new(),
            status: "downloading".into(),
            percent: 0.0,
            downloaded_bytes: 0,
            total_bytes: 0,
            down_speed: 0,
            eta_secs: None,
            error: None,
            output_dir: String::new(),
            files: Vec::new(),
            options: MediaDownloadOptions::default(),
            stage: None,
            playlist_index: index,
            playlist_count: count,
            item: ItemProgress {
                streams: 2,
                ..Default::default()
            },
        }
    }

    fn line(percent: f32) -> ProgressLine {
        ProgressLine {
            percent,
            total_bytes: None,
            speed: None,
            eta_secs: None,
        }
    }

    #[test]
    fn item_marker() {
        assert_eq!(parse_item_marker("3/20"), Some((3, 20)));
        assert_eq!(parse_item_marker("03/20"), Some((3, 20)));
        assert_eq!(parse_item_marker("0/0"), Some((0, 0)));
        assert_eq!(parse_item_marker("NA"), None);
    }

    #[test]
    fn playlist_progress_covers_the_whole_list_and_never_goes_back() {
        let started = Instant::now();
        let mut snap = state(2, 4);
        apply_progress(&mut snap, line(100.0), started); // pista de vídeo del 2.º
        assert!((snap.percent - 37.5).abs() < 0.01, "{}", snap.percent);
        apply_progress(&mut snap, line(0.0), started); // empieza el audio
        assert!((snap.percent - 37.5).abs() < 0.01, "{}", snap.percent);
        apply_progress(&mut snap, line(100.0), started);
        assert!((snap.percent - 50.0).abs() < 0.01, "{}", snap.percent);
    }

    #[test]
    fn sponsorblock_timeout_is_not_a_download_failure() {
        assert!(super::sponsorblock_blocked(
            "Preprocessing: Unable to communicate with SponsorBlock API: Connection to sponsor.ajay.app timed out."
        ));
        assert!(!super::sponsorblock_blocked("Video unavailable"));
    }
}
