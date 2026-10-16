use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_plugin_shell::process::{CommandChild, CommandEvent};
use tokio::sync::Semaphore;

use crate::downloads::{kick_archive_jobs, DownloadFile, DownloadItem, MediaDownloadOptions};
use crate::ffmpeg;
use crate::paths;
use crate::AppState;

const PERSIST_FILE: &str = "media-jobs.json";
const TITLE_PREFIX: &str = "GODCONV:TITLE:";
const FILE_PREFIX: &str = "GODCONV:FILE:";

const MEDIA_HINTS: &[&str] = &[
    "youtube.com",
    "youtu.be",
    "youtube-nocookie.com",
    "music.youtube.com",
    "twitch.tv",
    "vimeo.com",
    "tiktok.com",
    "instagram.com",
    "facebook.com",
    "fb.watch",
    "x.com/",
    "twitter.com",
    "soundcloud.com",
    "dailymotion.com",
    "reddit.com",
    "bilibili.com",
    "rumble.com",
    "kick.com",
    "streamable.com",
    "bandcamp.com",
    "mixcloud.com",
];

pub struct MediaHub {
    next_id: u32,
    jobs: HashMap<u32, Arc<MediaHandle>>,
    gate: Arc<Semaphore>,
}

pub struct MediaHandle {
    pub cancelled: Arc<AtomicBool>,
    pub child: Arc<Mutex<Option<CommandChild>>>,
    pub state: tokio::sync::Mutex<MediaJobState>,
}

pub struct MediaJobState {
    pub id: u32,
    pub url: String,
    pub name: String,
    pub status: String,
    pub percent: f32,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub down_speed: u64,
    pub eta_secs: Option<u64>,
    pub error: Option<String>,
    pub output_dir: String,
    pub files: Vec<DownloadFile>,
    pub options: MediaDownloadOptions,
    playlist_index: u32,
    playlist_count: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MediaPersist {
    next_id: u32,
    jobs: Vec<MediaPersistJob>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MediaPersistJob {
    id: u32,
    url: String,
    name: String,
    status: String,
    percent: f32,
    downloaded_bytes: u64,
    total_bytes: u64,
    error: Option<String>,
    output_dir: String,
    files: Vec<DownloadFile>,
    #[serde(default)]
    options: MediaDownloadOptions,
}

impl MediaHub {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            jobs: HashMap::new(),
            gate: Arc::new(Semaphore::new(2)),
        }
    }
}

impl MediaJobState {
    fn to_item(&self) -> DownloadItem {
        DownloadItem {
            id: format!("media:{}", self.id),
            kind: "media".into(),
            engine_id: self.id,
            name: if self.name.trim().is_empty() {
                display_name_from_url(&self.url)
            } else {
                self.name.clone()
            },
            info_hash: String::new(),
            source: self.url.clone(),
            status: self.status.clone(),
            percent: self.percent,
            downloaded_bytes: self.downloaded_bytes,
            total_bytes: self.total_bytes,
            uploaded_bytes: 0,
            down_speed: self.down_speed,
            up_speed: 0,
            eta_secs: self.eta_secs,
            error: self.error.clone(),
            output_dir: self.output_dir.clone(),
            files: self.files.clone(),
            peers_live: 0,
            peers_connecting: 0,
            peers_seen: 0,
            media_options: Some(self.options.clone()),
            extract_audio: "none".into(),
            extract_subtitles: "none".into(),
            extract_audio_quality: "alta".into(),
            extract_status: None,
            extract_error: None,
            extracted_files: Vec::new(),
            extract_stage: None,
            extract_video: None,
            extract_videos: None,
            extract_step_percent: None,
            extract_notes: Vec::new(),
            extract_ocr_offer: Vec::new(),
            extract_ocr_suggest: Vec::new(),
        }
    }
}

pub fn is_media_url(source: &str) -> bool {
    let raw = source.trim();
    if raw.is_empty() {
        return false;
    }
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("magnet:") {
        return false;
    }
    if looks_like_infohash(raw) {
        return false;
    }
    if Path::new(raw).is_file() {
        return false;
    }

    let url_like =
        lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("www.");
    let known = MEDIA_HINTS.iter().any(|hint| lower.contains(hint));
    if !url_like && !known {
        return false;
    }

    let no_query = lower.split(['?', '#']).next().unwrap_or(&lower);
    if no_query.ends_with(".torrent") {
        return false;
    }
    true
}

pub fn normalize_media_url(source: &str) -> String {
    let s = source.trim();
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        s.to_string()
    } else {
        format!("https://{s}")
    }
}

fn looks_like_infohash(source: &str) -> bool {
    let s = source.trim();
    let hex = s.len() == 40 && s.chars().all(|c| c.is_ascii_hexdigit());
    let b32 = s.len() == 32
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() && !"01iloILO".contains(c));
    hex || b32
}

fn display_name_from_url(url: &str) -> String {
    url.split(['?', '#']).next().unwrap_or(url).to_string()
}

fn persist_path(app: &AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("godconv"))
        .join(PERSIST_FILE)
}

fn cache_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .app_cache_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("godconv-cache"))
        .join("yt-dlp")
}

pub async fn initialize(app: AppHandle) {
    let path = persist_path(&app);
    let persist = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<MediaPersist>(&raw).ok());
    let Some(persist) = persist else {
        return;
    };

    let state = app.state::<AppState>();
    let mut hub = state.media.lock().await;
    hub.next_id = persist.next_id.max(1);
    for job in persist.jobs {
        let mut status = job.status;
        if status == "downloading" || status == "queued" || status == "checking" {
            status = "paused".into();
        }
        let id = job.id;
        hub.next_id = hub.next_id.max(id + 1);
        hub.jobs.insert(
            id,
            Arc::new(MediaHandle {
                cancelled: Arc::new(AtomicBool::new(true)),
                child: Arc::new(Mutex::new(None)),
                state: tokio::sync::Mutex::new(MediaJobState {
                    id,
                    url: job.url,
                    name: job.name,
                    status,
                    percent: job.percent,
                    downloaded_bytes: job.downloaded_bytes,
                    total_bytes: job.total_bytes,
                    down_speed: 0,
                    eta_secs: None,
                    error: job.error,
                    output_dir: job.output_dir,
                    files: job.files,
                    options: job.options,
                    playlist_index: 0,
                    playlist_count: 0,
                }),
            }),
        );
    }
}

async fn persist(app: &AppHandle, state: &AppState) {
    let (next_id, handles) = {
        let hub = state.media.lock().await;
        (hub.next_id, hub.jobs.values().cloned().collect::<Vec<_>>())
    };
    let mut jobs = Vec::with_capacity(handles.len());
    for handle in handles {
        let snap = handle.state.lock().await;
        jobs.push(MediaPersistJob {
            id: snap.id,
            url: snap.url.clone(),
            name: snap.name.clone(),
            status: snap.status.clone(),
            percent: snap.percent,
            downloaded_bytes: snap.downloaded_bytes,
            total_bytes: snap.total_bytes,
            error: snap.error.clone(),
            output_dir: snap.output_dir.clone(),
            files: snap.files.clone(),
            options: snap.options.clone(),
        });
    }
    jobs.sort_by_key(|job| job.id);
    let payload = MediaPersist { next_id, jobs };
    let path = persist_path(app);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(raw) = serde_json::to_string_pretty(&payload) {
        let _ = std::fs::write(path, raw);
    }
}

pub async fn snapshot_items(state: &AppState) -> (Vec<DownloadItem>, u64) {
    let handles = {
        let hub = state.media.lock().await;
        let mut pairs = hub
            .jobs
            .iter()
            .map(|(id, handle)| (*id, handle.clone()))
            .collect::<Vec<_>>();
        pairs.sort_by_key(|(id, _)| *id);
        pairs.into_iter().map(|(_, h)| h).collect::<Vec<_>>()
    };
    let mut items = Vec::with_capacity(handles.len());
    let mut down_speed = 0u64;
    for handle in handles {
        let snap = handle.state.lock().await;
        down_speed = down_speed.saturating_add(snap.down_speed);
        items.push(snap.to_item());
    }
    (items, down_speed)
}

pub async fn add(
    app: AppHandle,
    state: &AppState,
    url: String,
    output_dir: String,
    options: MediaDownloadOptions,
) -> Result<DownloadItem, String> {
    let url = normalize_media_url(&url);
    if url.trim().is_empty() {
        return Err("Pega un enlace de vídeo.".into());
    }
    std::fs::create_dir_all(&output_dir)
        .map_err(|e| format!("No se pudo crear la carpeta de salida: {e}"))?;

    let handle = {
        let mut hub = state.media.lock().await;
        let id = hub.next_id;
        hub.next_id += 1;
        let handle = Arc::new(MediaHandle {
            cancelled: Arc::new(AtomicBool::new(false)),
            child: Arc::new(Mutex::new(None)),
            state: tokio::sync::Mutex::new(MediaJobState {
                id,
                url: url.clone(),
                name: display_name_from_url(&url),
                status: "queued".into(),
                percent: 0.0,
                downloaded_bytes: 0,
                total_bytes: 0,
                down_speed: 0,
                eta_secs: None,
                error: None,
                output_dir: output_dir.clone(),
                files: Vec::new(),
                options,
                playlist_index: 0,
                playlist_count: 0,
            }),
        });
        hub.jobs.insert(id, handle.clone());
        handle
    };

    persist(&app, state).await;
    spawn_job(app, handle.clone());
    let item = handle.state.lock().await.to_item();
    Ok(item)
}

fn spawn_job(app: AppHandle, handle: Arc<MediaHandle>) {
    tauri::async_runtime::spawn(async move {
        run_job(app, handle).await;
    });
}

async fn run_job(app: AppHandle, handle: Arc<MediaHandle>) {
    let gate = {
        let state = app.state::<AppState>();
        let hub = state.media.lock().await;
        hub.gate.clone()
    };

    {
        let mut snap = handle.state.lock().await;
        if handle.cancelled.load(Ordering::SeqCst) {
            snap.status = "paused".into();
            snap.down_speed = 0;
            return;
        }
        snap.status = "queued".into();
        snap.error = None;
        snap.down_speed = 0;
    }

    let _permit = gate.acquire().await;
    if handle.cancelled.load(Ordering::SeqCst) {
        let mut snap = handle.state.lock().await;
        snap.status = "paused".into();
        return;
    }

    {
        let mut snap = handle.state.lock().await;
        snap.status = "checking".into();
    }

    let result = download_with_ytdlp(&app, &handle).await;
    {
        let mut snap = handle.state.lock().await;
        snap.down_speed = 0;
        snap.eta_secs = None;
        match result {
            Ok(()) => {
                snap.status = "done".into();
                snap.percent = 100.0;
                snap.error = None;
                if snap.total_bytes > 0 {
                    snap.downloaded_bytes = snap.total_bytes;
                }
            }
            Err(err) => {
                if handle.cancelled.load(Ordering::SeqCst) {
                    snap.status = "paused".into();
                    snap.error = None;
                } else {
                    snap.status = "error".into();
                    snap.error = Some(err);
                }
            }
        }
    }

    let item = handle.state.lock().await.to_item();
    if item.status == "done" {
        kick_archive_jobs(&app, std::slice::from_ref(&item)).await;
    }

    if let Some(state) = app.try_state::<AppState>() {
        persist(&app, &*state).await;
    }
}

fn sanitize_audio_format(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "m4a" | "aac" => "m4a".into(),
        "opus" => "opus".into(),
        "flac" => "flac".into(),
        "wav" => "wav".into(),
        "ogg" | "vorbis" => "vorbis".into(),
        _ => "mp3".into(),
    }
}

fn video_height_limit(quality: &str) -> Option<&str> {
    match quality.trim() {
        "2160" | "1440" | "1080" | "720" | "480" | "360" => Some(quality.trim()),
        _ => None,
    }
}

pub(crate) fn video_format_selector(opts: &MediaDownloadOptions, has_ffmpeg: bool) -> String {
    let height = video_height_limit(&opts.quality);
    if !has_ffmpeg {
        return match height {
            Some(h) => format!("b[height<={h}]/b"),
            None => "b".into(),
        };
    }
    let (vext, aext) = match opts.container.as_str() {
        "mp4" => ("[ext=mp4]", "[ext=m4a]"),
        "webm" => ("[ext=webm]", "[ext=webm]"),
        _ => ("", ""),
    };
    match height {
        Some(h) if vext.is_empty() => {
            format!("bv*[height<={h}]+ba/b[height<={h}]/bv*+ba/b")
        }
        Some(h) => {
            format!("bv*{vext}[height<={h}]+ba{aext}/bv*[height<={h}]+ba/b[height<={h}]/bv*+ba/b")
        }
        None if vext.is_empty() => "bv*+ba/b".into(),
        None => format!("bv*{vext}+ba{aext}/bv*+ba/b"),
    }
}

pub(crate) fn ytdlp_selection_args(opts: &MediaDownloadOptions, has_ffmpeg: bool) -> Vec<String> {
    let mut args = Vec::new();
    if opts.kind.eq_ignore_ascii_case("audio") {
        args.push("-f".into());
        args.push("ba/b".into());
        if has_ffmpeg {
            args.push("-x".into());
            args.push("--audio-format".into());
            args.push(sanitize_audio_format(&opts.audio_format));
            args.push("--audio-quality".into());
            args.push(sanitize_audio_quality(&opts.audio_quality));
        }
        return args;
    }
    args.push("-f".into());
    args.push(video_format_selector(opts, has_ffmpeg));
    if has_ffmpeg {
        match opts.container.as_str() {
            "mp4" | "mkv" | "webm" => {
                args.push("--merge-output-format".into());
                args.push(opts.container.clone());
            }
            _ => {}
        }
    }
    args
}

fn sanitize_audio_quality(value: &str) -> String {
    let v = value.trim().to_ascii_uppercase();
    if let Ok(n) = v.parse::<u8>() {
        if n <= 10 {
            return n.to_string();
        }
    }
    if let Some(kbps) = v.strip_suffix('K') {
        if let Ok(n) = kbps.parse::<u16>() {
            if (32..=512).contains(&n) {
                return format!("{n}K");
            }
        }
    }
    "0".into()
}

fn sanitize_sub_langs(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '*' | ',' | '-' | '_'))
        .collect();
    let parts: Vec<&str> = cleaned.split(',').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return "es.*,en.*".into();
    }
    if parts.iter().any(|p| p.eq_ignore_ascii_case("all")) {
        return "all".into();
    }
    parts.join(",")
}

fn ytdlp_subtitle_args(opts: &MediaDownloadOptions, has_ffmpeg: bool) -> Vec<String> {
    let mode = opts.subtitles.trim().to_ascii_lowercase();
    if opts.kind.eq_ignore_ascii_case("audio") || mode == "none" || mode.is_empty() {
        return Vec::new();
    }
    let mut args = vec![
        "--sub-langs".into(),
        sanitize_sub_langs(&opts.sub_langs),
        "--write-subs".into(),
    ];
    if opts.auto_subs {
        args.push("--write-auto-subs".into());
    }
    if !has_ffmpeg {
        return args;
    }
    match mode.as_str() {
        "embed" => args.push("--embed-subs".into()),
        "srt" | "vtt" | "ass" | "lrc" => {
            args.push("--convert-subs".into());
            args.push(mode);
        }
        _ => {}
    }
    args
}

fn ytdlp_extra_args(opts: &MediaDownloadOptions, has_ffmpeg: bool) -> Vec<String> {
    let mut args = Vec::new();
    if !has_ffmpeg {
        return args;
    }
    if opts.embed_chapters {
        args.push("--embed-chapters".into());
    }
    if opts.sponsorblock {
        args.push("--sponsorblock-remove".into());
        args.push("sponsor,selfpromo,interaction".into());
    }
    args
}

fn ytdlp_thumbnail_args(opts: &MediaDownloadOptions, has_ffmpeg: bool) -> Vec<String> {
    if !opts.embed_thumbnail {
        return Vec::new();
    }
    if has_ffmpeg {
        vec![
            "--embed-thumbnail".into(),
            "--convert-thumbnails".into(),
            "jpg".into(),
        ]
    } else {
        vec!["--write-thumbnail".into()]
    }
}

pub(crate) fn ytdlp_output_template(playlist: bool) -> &'static str {
    if playlist {
        "%(playlist_title|title).180B/%(playlist_index)s - %(title).180B [%(id)s].%(ext)s"
    } else {
        "%(title).180B/%(title).180B [%(id)s].%(ext)s"
    }
}

async fn download_with_ytdlp(app: &AppHandle, handle: &MediaHandle) -> Result<(), String> {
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

    let ffmpeg_bin = ffmpeg::resolve_bin_path("ffmpeg");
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

    let cmd = ffmpeg::sidecar_or_path(app, "yt-dlp").map_err(|e| missing_ytdlp(&e))?;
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

async fn remember_file(handle: &MediaHandle, path: &str) {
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

fn looks_like_file_lock_error(stderr: &str) -> bool {
    stderr.lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        lower.contains("winerror 5")
            || lower.contains("winerror 32")
            || lower.contains("[errno 13]")
            || lower.contains("acceso denegado")
            || lower.contains("access is denied")
            || lower.contains("permission denied")
            || lower.contains("being used by another process")
            || lower.contains("utilizado por otro proceso")
            || lower.contains("el proceso no tiene acceso")
            || lower.contains("el proceso no puede obtener acceso")
    })
}

fn parse_rename_paths_from_stderr(stderr: &str) -> Option<(PathBuf, PathBuf)> {
    for line in stderr.lines().rev() {
        let Some(arrow) = line.find(" -> ") else {
            continue;
        };
        let dest_raw = strip_outer_quotes(line[arrow + 4..].trim());
        if dest_raw.is_empty() {
            continue;
        }
        let Some(src_raw) = extract_last_quoted(line[..arrow].trim()) else {
            continue;
        };
        if src_raw.is_empty() {
            continue;
        }
        return Some((
            unescape_python_path(&src_raw),
            unescape_python_path(&dest_raw),
        ));
    }
    None
}

fn strip_outer_quotes(s: &str) -> String {
    let s = s.trim();
    let bytes = s.as_bytes();
    if bytes.len() >= 2
        && (bytes[0] == b'\'' || bytes[0] == b'"')
        && bytes[0] == bytes[bytes.len() - 1]
    {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

fn extract_last_quoted(s: &str) -> Option<String> {
    let end = s.rfind(['\'', '"'])?;
    let quote = s[end..].chars().next()?;
    let start = s[..end].rfind(quote)?;
    Some(s[start + quote.len_utf8()..end].to_string())
}

fn unescape_python_path(raw: &str) -> PathBuf {
    if !raw.contains(r"\\") && !raw.contains(r"\'") && !raw.contains(r#"\""#) {
        return PathBuf::from(raw);
    }
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('\'') => out.push('\''),
                Some('"') => out.push('"'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    PathBuf::from(out)
}

fn strip_temp_component(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    let (stem, ext) = name.rsplit_once('.')?;
    let real_stem = stem.strip_suffix(".temp")?;
    if real_stem.is_empty() {
        return None;
    }
    Some(path.with_file_name(format!("{real_stem}.{ext}")))
}

fn with_temp_component(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    let (stem, ext) = name.rsplit_once('.')?;
    if stem.ends_with(".temp") || stem.is_empty() || ext.is_empty() {
        return None;
    }
    Some(path.with_file_name(format!("{stem}.temp.{ext}")))
}

fn url_video_id(url: &str) -> Option<String> {
    let url = url.trim();
    if let Some(v) = url.split("v=").nth(1) {
        let id = v.split(['&', '#', '/']).next().unwrap_or("").trim();
        if !id.is_empty() {
            return Some(id.to_string());
        }
    }
    for marker in ["youtu.be/", "youtube.com/shorts/", "youtube.com/live/"] {
        if let Some(rest) = url.split(marker).nth(1) {
            let id = rest.split(['?', '&', '#', '/']).next().unwrap_or("").trim();
            if !id.is_empty() {
                return Some(id.to_string());
            }
        }
    }
    None
}

fn candidate_renames(snap: &MediaJobState, stderr: &str) -> Vec<(PathBuf, PathBuf)> {
    let mut out = Vec::new();
    let mut push = |src: PathBuf, dest: PathBuf| {
        if src != dest && !out.iter().any(|(s, d)| s == &src && d == &dest) {
            out.push((src, dest));
        }
    };

    if let Some((src, dest)) = parse_rename_paths_from_stderr(stderr) {
        push(src, dest);
    }

    let dir = PathBuf::from(&snap.output_dir);
    for file in &snap.files {
        let path = if Path::new(&file.name).is_absolute() {
            PathBuf::from(&file.name)
        } else {
            dir.join(&file.name)
        };
        if let Some(dest) = strip_temp_component(&path) {
            push(path.clone(), dest);
        }
        if let Some(temp) = with_temp_component(&path) {
            push(temp, path);
        }
    }

    if let Some(id) = url_video_id(&snap.url) {
        let needle = format!("[{id}]");
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if name.contains(&needle) {
                    if let Some(dest) = strip_temp_component(&path) {
                        push(path, dest);
                    }
                }
            }
        }
    }

    out
}

fn clear_readonly(path: &Path) {
    if let Ok(meta) = std::fs::metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            perms.set_readonly(false);
            let _ = std::fs::set_permissions(path, perms);
        }
    }
}

async fn robust_rename(src: &Path, dest: &Path) -> Result<(), String> {
    if src == dest {
        return Ok(());
    }
    if !src.exists() {
        if dest.is_file() {
            return Ok(());
        }
        return Err("No está el fichero temporal".into());
    }

    const ATTEMPTS: u32 = 10;
    let mut last_err: Option<String> = None;

    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            let shift = attempt.min(4).saturating_sub(1);
            let ms = (200u64.saturating_mul(2u64.pow(shift))).min(2000);
            tokio::time::sleep(Duration::from_millis(ms)).await;
        }

        clear_readonly(src);
        if dest.exists() {
            clear_readonly(dest);
            let _ = std::fs::remove_file(dest);
        }

        match std::fs::rename(src, dest) {
            Ok(()) => return Ok(()),
            Err(e) => last_err = Some(e.to_string()),
        }

        match std::fs::copy(src, dest) {
            Ok(_) => {
                clear_readonly(src);
                let _ = std::fs::remove_file(src);
                if dest.is_file() {
                    return Ok(());
                }
            }
            Err(e) => last_err = Some(e.to_string()),
        }
    }

    Err(last_err.unwrap_or_else(|| "No se pudo mover el archivo de salida".into()))
}

async fn recover_locked_output(handle: &MediaHandle, stderr: &str) -> bool {
    let pairs = {
        let snap = handle.state.lock().await;
        candidate_renames(&snap, stderr)
    };
    for (src, dest) in pairs {
        if robust_rename(&src, &dest).await.is_ok() {
            remember_file(handle, &dest.to_string_lossy()).await;
            return true;
        }
        if dest.is_file() && !src.exists() {
            if dest.metadata().map(|m| m.len() > 0).unwrap_or(false) {
                remember_file(handle, &dest.to_string_lossy()).await;
                return true;
            }
        }
    }
    false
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

fn kill_job(handle: &MediaHandle) {
    if let Ok(mut guard) = handle.child.lock() {
        if let Some(child) = guard.take() {
            let pid = child.pid();
            let _ = child.kill();
            #[cfg(windows)]
            {
                let _ = std::process::Command::new("taskkill")
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
            }
            #[cfg(not(windows))]
            let _ = pid;
        }
    }
}

pub async fn pause(app: &AppHandle, state: &AppState, id: u32) -> Result<(), String> {
    let handle = require_job(state, id).await?;
    handle.cancelled.store(true, Ordering::SeqCst);
    kill_job(&handle);
    {
        let mut snap = handle.state.lock().await;
        if snap.status != "done" && snap.status != "error" {
            snap.status = "paused".into();
            snap.down_speed = 0;
            snap.eta_secs = None;
        }
    }
    persist(app, state).await;
    Ok(())
}

pub async fn start(app: AppHandle, state: &AppState, id: u32) -> Result<(), String> {
    let handle = require_job(state, id).await?;
    {
        let snap = handle.state.lock().await;
        if snap.status == "downloading" || snap.status == "queued" || snap.status == "checking" {
            return Ok(());
        }
        if snap.status == "done" {
            return Err("Esta descarga ya está completada.".into());
        }
    }

    let previous_error = {
        let snap = handle.state.lock().await;
        snap.error.clone().unwrap_or_default()
    };
    if looks_like_file_lock_error(&previous_error)
        && recover_locked_output(&handle, &previous_error).await
    {
        {
            let mut snap = handle.state.lock().await;
            snap.status = "done".into();
            snap.percent = 100.0;
            snap.error = None;
            snap.down_speed = 0;
            snap.eta_secs = None;
            if snap.total_bytes > 0 {
                snap.downloaded_bytes = snap.total_bytes;
            }
        }
        persist(&app, state).await;
        return Ok(());
    }

    handle.cancelled.store(false, Ordering::SeqCst);
    {
        let mut snap = handle.state.lock().await;
        snap.status = "queued".into();
        snap.error = None;
    }
    persist(&app, state).await;
    spawn_job(app, handle);
    Ok(())
}

pub async fn forget(app: AppHandle, state: &AppState, id: u32) -> Result<(), String> {
    let handle = {
        let mut hub = state.media.lock().await;
        hub.jobs
            .remove(&id)
            .ok_or_else(|| "No encuentro esa descarga.".to_string())?
    };
    handle.cancelled.store(true, Ordering::SeqCst);
    kill_job(&handle);
    persist(&app, state).await;
    Ok(())
}

pub async fn delete(app: AppHandle, state: &AppState, id: u32) -> Result<(), String> {
    let handle = {
        let mut hub = state.media.lock().await;
        hub.jobs
            .remove(&id)
            .ok_or_else(|| "No encuentro esa descarga.".to_string())?
    };
    handle.cancelled.store(true, Ordering::SeqCst);
    kill_job(&handle);
    let snap = handle.state.lock().await;
    remove_job_files(&snap);
    drop(snap);
    persist(&app, state).await;
    Ok(())
}

fn remove_job_files(snap: &MediaJobState) {
    let out = PathBuf::from(&snap.output_dir);
    for file in &snap.files {
        let path = if Path::new(&file.name).is_absolute() {
            PathBuf::from(&file.name)
        } else {
            out.join(&file.name)
        };
        remove_with_parts(&path, &out);
    }
}

fn remove_with_parts(path: &Path, output_dir: &Path) {
    if !path.starts_with(output_dir) {
        return;
    }
    let _ = std::fs::remove_file(path);
    let mut part = OsString::from(path.as_os_str());
    part.push(".part");
    let _ = std::fs::remove_file(Path::new(&part));
    let mut ytdl = OsString::from(path.as_os_str());
    ytdl.push(".ytdl");
    let _ = std::fs::remove_file(Path::new(&ytdl));
    if let Some(temp) = with_temp_component(path) {
        let _ = std::fs::remove_file(temp);
    }
}

async fn require_job(state: &AppState, id: u32) -> Result<Arc<MediaHandle>, String> {
    let hub = state.media.lock().await;
    hub.jobs
        .get(&id)
        .cloned()
        .ok_or_else(|| "No encuentro esa descarga.".into())
}

#[derive(Debug, Clone, Copy)]
struct ProgressLine {
    percent: f32,
    total_bytes: Option<u64>,
    speed: Option<u64>,
    eta_secs: Option<u64>,
}

fn parse_playlist_item(rest: &str) -> Option<(u32, u32)> {
    let rest = rest.strip_prefix("Downloading item ")?;
    let mut parts = rest.split(" of ");
    let index: u32 = parts.next()?.trim().parse().ok()?;
    let count: u32 = parts.next()?.trim().parse().ok()?;
    (index > 0 && count > 0).then_some((index, count))
}

fn parse_download_progress(rest: &str) -> Option<ProgressLine> {
    let pct_idx = rest.find('%')?;
    let before = rest[..pct_idx].trim();
    let pct_str = before.rsplit(' ').next().unwrap_or(before);
    let percent: f32 = pct_str.parse().ok()?;
    if !percent.is_finite() {
        return None;
    }

    let after = rest[pct_idx + 1..].trim();
    let mut total_bytes = None;
    let mut speed = None;
    let mut eta_secs = None;

    if let Some(idx) = after.find("of ") {
        let size_part = after[idx + 3..].trim().trim_start_matches('~').trim();
        total_bytes = parse_leading_size(size_part);
    }
    if let Some(idx) = after.find("at ") {
        let speed_part = after[idx + 3..].trim();
        if !speed_part.to_ascii_lowercase().starts_with("unknown") {
            speed = parse_leading_size(speed_part);
        }
    }
    if let Some(eta_pos) = after.to_ascii_uppercase().find("ETA ") {
        let eta_part = after[eta_pos + 4..].trim();
        let token = eta_part.split_whitespace().next().unwrap_or("");
        eta_secs = parse_eta(token);
    }

    Some(ProgressLine {
        percent,
        total_bytes,
        speed,
        eta_secs,
    })
}

fn parse_leading_size(text: &str) -> Option<u64> {
    let text = text.trim();
    let mut num_end = 0;
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return None;
    }
    while num_end < chars.len() && (chars[num_end].is_ascii_digit() || chars[num_end] == '.') {
        num_end += 1;
    }
    if num_end == 0 {
        return None;
    }
    let value: f64 = chars[..num_end].iter().collect::<String>().parse().ok()?;
    let unit: String = chars[num_end..]
        .iter()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    if unit.is_empty() {
        return Some(value.round() as u64);
    }
    Some(iec_bytes(value, &unit))
}

fn iec_bytes(value: f64, unit: &str) -> u64 {
    let u = unit.trim().to_ascii_uppercase();
    let mul = if u.starts_with("KI") {
        1024.0
    } else if u.starts_with("MI") {
        1024.0 * 1024.0
    } else if u.starts_with("GI") {
        1024.0 * 1024.0 * 1024.0
    } else if u.starts_with("TI") {
        1024.0 * 1024.0 * 1024.0 * 1024.0
    } else if u.starts_with('K') {
        1000.0
    } else if u.starts_with('M') {
        1_000_000.0
    } else if u.starts_with('G') {
        1_000_000_000.0
    } else if u.starts_with('T') {
        1_000_000_000_000.0
    } else {
        1.0
    };
    (value * mul).max(0.0).round() as u64
}

fn parse_eta(token: &str) -> Option<u64> {
    if token.is_empty() || token.eq_ignore_ascii_case("unknown") || token == "-" {
        return None;
    }
    let parts: Vec<u64> = token.split(':').filter_map(|p| p.parse().ok()).collect();
    match parts.as_slice() {
        [s] => Some(*s),
        [m, s] => Some(m * 60 + s),
        [h, m, s] => Some(h * 3600 + m * 60 + s),
        _ => None,
    }
}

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
    forget(app, &state, id).await
}

#[tauri::command]
pub async fn media_delete(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    id: u32,
) -> Result<(), String> {
    delete(app, &state, id).await
}

#[cfg(test)]
mod tests {
    use super::{
        is_media_url, looks_like_file_lock_error, parse_download_progress, parse_eta,
        parse_leading_size, parse_playlist_item, parse_rename_paths_from_stderr,
        strip_temp_component, unescape_python_path, url_video_id, video_format_selector,
        with_temp_component, ytdlp_output_template, ytdlp_selection_args,
    };
    use crate::downloads::MediaDownloadOptions;
    use std::path::PathBuf;

    #[test]
    fn detects_typical_platforms() {
        assert!(is_media_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ"));
        assert!(is_media_url("https://youtu.be/xxxx"));
        assert!(is_media_url("youtu.be/xxxx"));
        assert!(is_media_url("https://www.tiktok.com/@user/video/123"));
        assert!(is_media_url("https://vimeo.com/123"));
        assert!(!is_media_url("magnet:?xt=urn:btih:abc"));
        assert!(!is_media_url("https://cdn.example.com/file.torrent"));
        assert!(!is_media_url("cab507494d02ebb1178b38f2e9d7be299c86b862"));
    }

    #[test]
    fn progress_line() {
        let p = parse_download_progress("45.2% of  12.34MiB at  1.10MiB/s ETA 00:06").unwrap();
        assert!((p.percent - 45.2).abs() < 0.01);
        assert!(p.total_bytes.unwrap() > 12 * 1024 * 1024);
        assert!(p.speed.unwrap() > 1_000_000);
        assert_eq!(p.eta_secs, Some(6));
    }

    #[test]
    fn estimated_progress_line() {
        let p = parse_download_progress("12.3% of ~  50.00MiB at  500.00KiB/s ETA 01:02").unwrap();
        assert!((p.percent - 12.3).abs() < 0.01);
        assert_eq!(p.eta_secs, Some(62));
    }

    #[test]
    fn playlist_and_sizes() {
        assert_eq!(
            parse_playlist_item("Downloading item 3 of 12"),
            Some((3, 12))
        );
        assert_eq!(parse_eta("01:02:03"), Some(3723));
        assert!(parse_leading_size("2.50MiB at").unwrap() > 2 * 1024 * 1024);
    }

    #[test]
    fn parses_windows_rename_error() {
        let err = r#"[WinError 5] Acceso denegado: 'C:\\Users\\usuario\\Downloads\\God Converter\\Canal Ejemplo - Lucía, sobre su viaje por la sierra： ＂No volvemos, ¿para qué？＂ [Qz8vN2kLp4T].temp.mp4' -> 'C:\\Users\\usuario\\Downloads\\God Converter\\Canal Ejemplo - Lucía, sobre su viaje por la sierra： ＂No volvemos, ¿para qué？＂ [Qz8vN2kLp4T].mp4'"#;
        let (src, dest) = parse_rename_paths_from_stderr(err).unwrap();
        assert!(src.ends_with("Canal Ejemplo - Lucía, sobre su viaje por la sierra： ＂No volvemos, ¿para qué？＂ [Qz8vN2kLp4T].temp.mp4"));
        assert!(dest.ends_with("Canal Ejemplo - Lucía, sobre su viaje por la sierra： ＂No volvemos, ¿para qué？＂ [Qz8vN2kLp4T].mp4"));
        assert!(!src.to_string_lossy().contains(r"\\"));
        assert!(looks_like_file_lock_error(err));
        assert!(!looks_like_file_lock_error("ERROR: Video unavailable"));
    }

    #[test]
    fn temp_component_roundtrip() {
        let path = PathBuf::from(r"C:\out\title [abc].temp.mp4");
        let dest = strip_temp_component(&path).unwrap();
        assert_eq!(dest.file_name().unwrap(), "title [abc].mp4");
        assert_eq!(with_temp_component(&dest).unwrap(), path);
        assert_eq!(
            url_video_id("https://www.youtube.com/watch?v=Qz8vN2kLp4T"),
            Some("Qz8vN2kLp4T".into())
        );
        let unescaped = unescape_python_path(r"C:\\Users\\usuario\\file.mp4");
        assert_eq!(unescaped, PathBuf::from(r"C:\Users\usuario\file.mp4"));
    }

    #[test]
    fn robust_rename_moves_temp_file() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = std::env::temp_dir().join(format!(
                "godconv-rename-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let src = dir.join("clip.temp.mp4");
            let dest = dir.join("clip.mp4");
            std::fs::write(&src, b"video").unwrap();
            super::robust_rename(&src, &dest).await.unwrap();
            assert_eq!(std::fs::read(&dest).unwrap(), b"video");
            assert!(!src.exists());
            let _ = std::fs::remove_dir_all(&dir);
        });
    }

    #[test]
    fn video_format_respects_height_and_container() {
        let opts = MediaDownloadOptions {
            quality: "1080".into(),
            container: "mp4".into(),
            ..Default::default()
        };
        let selector = video_format_selector(&opts, true);
        assert!(selector.contains("height<=1080"));
        assert!(selector.contains("ext=mp4"));
        let args = ytdlp_selection_args(&opts, true);
        assert!(args
            .windows(2)
            .any(|w| w[0] == "--merge-output-format" && w[1] == "mp4"));
    }

    #[test]
    fn audio_extract_uses_ffmpeg() {
        let opts = MediaDownloadOptions {
            kind: "audio".into(),
            audio_format: "flac".into(),
            ..Default::default()
        };
        let args = ytdlp_selection_args(&opts, true);
        assert!(args.contains(&"-x".into()));
        assert!(args
            .windows(2)
            .any(|w| w[0] == "--audio-format" && w[1] == "flac"));
        let no_ffmpeg = ytdlp_selection_args(&opts, false);
        assert!(!no_ffmpeg.contains(&"-x".into()));
    }

    #[test]
    fn subtitle_args_follow_options() {
        let opts = MediaDownloadOptions {
            subtitles: "vtt".into(),
            sub_langs: "es.*, en.*;rm -rf".into(),
            auto_subs: false,
            ..Default::default()
        };
        let args = super::ytdlp_subtitle_args(&opts, true);
        assert!(args.windows(2).any(|w| w[0] == "--sub-langs" && w[1] == "es.*,en.*rm-rf"));
        assert!(!args.contains(&"--write-auto-subs".into()));
        assert!(args.windows(2).any(|w| w[0] == "--convert-subs" && w[1] == "vtt"));

        let all = MediaDownloadOptions {
            subtitles: "embed".into(),
            sub_langs: "all".into(),
            ..Default::default()
        };
        let args = super::ytdlp_subtitle_args(&all, true);
        assert!(args.windows(2).any(|w| w[0] == "--sub-langs" && w[1] == "all"));
        assert!(args.contains(&"--write-auto-subs".into()));
        assert!(args.contains(&"--embed-subs".into()));

        let audio = MediaDownloadOptions {
            kind: "audio".into(),
            subtitles: "srt".into(),
            ..Default::default()
        };
        assert!(super::ytdlp_subtitle_args(&audio, true).is_empty());
    }

    #[test]
    fn audio_quality_is_sanitized() {
        assert_eq!(super::sanitize_audio_quality("320k"), "320K");
        assert_eq!(super::sanitize_audio_quality("5"), "5");
        assert_eq!(super::sanitize_audio_quality("99"), "0");
        assert_eq!(super::sanitize_audio_quality("--exec"), "0");
    }

    #[test]
    fn media_output_uses_title_folder() {
        assert!(ytdlp_output_template(false).starts_with("%(title).180B/"));
        assert!(ytdlp_output_template(true).starts_with("%(playlist_title|title).180B/"));
    }
}
