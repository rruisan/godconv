//! ffmpeg con progreso por archivo (`-progress`) para los trabajos de conversión.

use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::convert::model::JobProgress;
use crate::convert::progress::emit_progress;
use crate::infra::ffmpeg::{kill_child, parse_clock_to_us, parse_out_time_us, useful_ffmpeg_error};
use crate::infra::sidecar::{missing_tool_message, sidecar_or_path};
use tauri::{AppHandle, Emitter};
use tauri_plugin_shell::process::{CommandChild, CommandEvent};

pub async fn run_ffmpeg_progress(
    app: &AppHandle,
    mut args: Vec<String>,
    duration_ms: Option<i64>,
    job_id: &str,
    cancelled: Arc<AtomicBool>,
    child_slot: Arc<Mutex<Option<CommandChild>>>,
) -> Result<(), String> {
    let progress_path = std::env::temp_dir().join(format!("godconv-{job_id}.ffprog"));
    let _ = fs::remove_file(&progress_path);

    args.insert(0, "-hide_banner".into());
    args.insert(1, "-nostdin".into());
    args.insert(2, "-nostats".into());
    args.insert(3, "-progress".into());
    args.insert(4, progress_path.to_string_lossy().into_owned());

    crate::infra::log::process_start("ffmpeg", &args);
    let cmd = sidecar_or_path(app, "ffmpeg")?;
    let (mut rx, child) = cmd
        .args(args)
        .spawn()
        .map_err(|e| missing_tool_message("ffmpeg", &e.to_string()))?;

    if let Ok(mut slot) = child_slot.lock() {
        *slot = Some(child);
    }

    let stop_poll = Arc::new(AtomicBool::new(false));
    let poller = {
        let app = app.clone();
        let job_id = job_id.to_string();
        let cancelled = cancelled.clone();
        let stop_poll = stop_poll.clone();
        let progress_path = progress_path.clone();
        thread::spawn(move || {
            poll_progress_file(
                app,
                job_id,
                duration_ms,
                progress_path,
                cancelled,
                stop_poll,
            )
        })
    };

    let mut stderr_buf = String::new();
    let mut duration_ms = duration_ms;
    let started = Instant::now();
    let mut last_emit = Instant::now();
    let mut finished_ok = false;
    let mut last_out_us: i64 = 0;

    while let Some(event) = rx.recv().await {
        if cancelled.load(Ordering::SeqCst) {
            stop_poll.store(true, Ordering::SeqCst);
            kill_child(&child_slot);
            let _ = poller.join();
            let _ = fs::remove_file(&progress_path);
            crate::infra::log::process_end("ffmpeg", None);
            return Err("Cancelado".into());
        }
        match event {
            CommandEvent::Stderr(bytes) => {
                let chunk = String::from_utf8_lossy(&bytes);
                for line in chunk.lines() {
                    crate::infra::log::process_line("ffmpeg", line);
                }
                stderr_buf.push_str(&chunk);
                if duration_ms.is_none() {
                    if let Some(ms) = parse_duration_ms(&stderr_buf) {
                        duration_ms = Some(ms);
                    }
                }
                if let Some(us) = parse_stats_time_us(&chunk) {
                    last_out_us = us;
                    if last_emit.elapsed().as_millis() >= 200 {
                        last_emit = Instant::now();
                        emit_progress(app, job_id, duration_ms, last_out_us, None, started);
                    }
                }
            }
            CommandEvent::Terminated(payload) => {
                stop_poll.store(true, Ordering::SeqCst);
                kill_child(&child_slot);
                let _ = poller.join();
                if let Some(snap) = read_progress_snapshot(&progress_path) {
                    last_out_us = snap.out_us.max(last_out_us);
                    finished_ok = finished_ok || snap.ended;
                }
                let _ = fs::remove_file(&progress_path);
                let code = payload.code.unwrap_or(1);
                crate::infra::log::process_end("ffmpeg", Some(code));
                if cancelled.load(Ordering::SeqCst) {
                    return Err("Cancelado".into());
                }
                if code == 0 || finished_ok {
                    let _ = app.emit(
                        "job-progress",
                        JobProgress {
                            id: job_id.to_string(),
                            percent: 100.0,
                            eta_secs: Some(0),
                            encoded_ms: duration_ms.unwrap_or(last_out_us / 1000),
                            elapsed_secs: started.elapsed().as_secs(),
                            stage: None,
                        },
                    );
                    return Ok(());
                }
                return Err(useful_ffmpeg_error(&stderr_buf));
            }
            CommandEvent::Error(err) => {
                stop_poll.store(true, Ordering::SeqCst);
                kill_child(&child_slot);
                let _ = poller.join();
                let _ = fs::remove_file(&progress_path);
                return Err(err);
            }
            _ => {}
        }
    }

    stop_poll.store(true, Ordering::SeqCst);
    kill_child(&child_slot);
    let _ = poller.join();
    let _ = fs::remove_file(&progress_path);
    if cancelled.load(Ordering::SeqCst) {
        return Err("Cancelado".into());
    }
    if finished_ok {
        return Ok(());
    }
    Err(useful_ffmpeg_error(&stderr_buf))
}

struct ProgressSnap {
    out_us: i64,
    speed: Option<f32>,
    ended: bool,
}

fn poll_progress_file(
    app: AppHandle,
    job_id: String,
    duration_ms: Option<i64>,
    path: PathBuf,
    cancelled: Arc<AtomicBool>,
    stop_poll: Arc<AtomicBool>,
) {
    let started = Instant::now();
    while !stop_poll.load(Ordering::SeqCst) && !cancelled.load(Ordering::SeqCst) {
        if let Some(snap) = read_progress_snapshot(&path) {
            emit_progress(&app, &job_id, duration_ms, snap.out_us, snap.speed, started);
            if snap.ended {
                break;
            }
        } else {
            emit_progress(&app, &job_id, duration_ms, 0, None, started);
        }
        thread::sleep(Duration::from_millis(150));
    }
}

fn read_progress_snapshot(path: &PathBuf) -> Option<ProgressSnap> {
    let mut file = fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if len == 0 {
        return None;
    }
    let start = len.saturating_sub(8192);
    if start > 0 {
        let _ = file.seek(SeekFrom::Start(start));
    }
    let mut buf = String::new();
    file.read_to_string(&mut buf).ok()?;
    let mut out_us = 0i64;
    let mut speed = None;
    let mut ended = false;
    let mut saw_any = false;
    for line in buf.lines() {
        let line = line.trim();
        if let Some(us) = parse_out_time_us(line) {
            if us >= 0 {
                out_us = us;
                saw_any = true;
            }
        }
        if let Some(s) = parse_speed(line) {
            speed = Some(s);
            saw_any = true;
        }
        if line == "progress=end" {
            ended = true;
            saw_any = true;
        }
    }
    saw_any.then_some(ProgressSnap {
        out_us,
        speed,
        ended,
    })
}

fn parse_speed(line: &str) -> Option<f32> {
    let rest = line.trim().strip_prefix("speed=")?.trim();
    let rest = rest.trim_end_matches('x').trim();
    if rest == "N/A" || rest.is_empty() {
        return None;
    }
    rest.parse().ok().filter(|v: &f32| *v > 0.01)
}

fn parse_duration_ms(stderr: &str) -> Option<i64> {
    let idx = stderr.find("Duration:")?;
    let token = stderr[idx + 9..].split(',').next()?.trim();
    parse_clock_to_us(token).map(|us| us / 1000)
}

fn parse_stats_time_us(chunk: &str) -> Option<i64> {
    let idx = chunk.rfind("time=")?;
    let token = chunk[idx + 5..].split_whitespace().next()?.trim();
    if token.starts_with("N/A") {
        return None;
    }
    parse_clock_to_us(token)
}
