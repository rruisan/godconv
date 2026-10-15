use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter};
use tauri_plugin_shell::process::{CommandChild, CommandEvent};
use tauri_plugin_shell::{process::Command, ShellExt};

use crate::types::JobProgress;

pub fn unique_output(
    dir: &std::path::Path,
    stem: &str,
    ext: &str,
    input: &std::path::Path,
) -> std::path::PathBuf {
    let mut n = 0u32;
    loop {
        let name = if n == 0 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}-{n}.{ext}")
        };
        let candidate = dir.join(name);
        if !candidate.exists() && candidate != input {
            return candidate;
        }
        n += 1;
        if n > 10_000 {
            return dir.join(format!("{stem}-{}.{}", uuid::Uuid::new_v4(), ext));
        }
    }
}

pub fn sidecar_or_path(app: &AppHandle, name: &str) -> Result<Command, String> {
    if let Ok(cmd) = app.shell().sidecar(name) {
        return Ok(cmd);
    }
    let nested = format!("binaries/{name}");
    if let Ok(cmd) = app.shell().sidecar(&nested) {
        return Ok(cmd);
    }
    Ok(app.shell().command(name))
}

pub fn resolve_bin_path(name: &str) -> Option<PathBuf> {
    let triple = env!("TARGET_TRIPLE");
    let exe_name = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let triple_name = if cfg!(windows) {
        format!("{name}-{triple}.exe")
    } else {
        format!("{name}-{triple}")
    };

    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(&exe_name));
            candidates.push(dir.join(&triple_name));
        }
    }
    let binaries = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("binaries");
    if !triple.is_empty() {
        candidates.push(binaries.join(&triple_name));
    }
    candidates.push(binaries.join(&exe_name));
    candidates.into_iter().find(|path| path.is_file())
}

pub async fn run_capture(
    app: &AppHandle,
    bin: &str,
    args: Vec<String>,
) -> Result<(Vec<u8>, Vec<u8>, i32), String> {
    let cmd = sidecar_or_path(app, bin)?;
    let output = cmd
        .args(args)
        .output()
        .await
        .map_err(|e| missing_tool_message(bin, &e.to_string()))?;
    let code = output.status.code().unwrap_or(1);
    Ok((output.stdout, output.stderr, code))
}

/// Ejecuta ffmpeg informando de los ms de salida ya escritos; se puede cancelar.
pub async fn run_ffmpeg_watch(
    app: &AppHandle,
    args: Vec<String>,
    cancelled: &AtomicBool,
    mut on_out_ms: impl FnMut(i64),
) -> Result<(), String> {
    let mut full: Vec<String> = [
        "-hide_banner",
        "-nostdin",
        "-nostats",
        "-loglevel",
        "error",
        "-progress",
        "pipe:1",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    full.extend(args);

    let cmd = sidecar_or_path(app, "ffmpeg")?;
    let (mut rx, child) = cmd
        .args(full)
        .spawn()
        .map_err(|e| missing_tool_message("ffmpeg", &e.to_string()))?;
    let mut child = Some(child);
    let mut stderr = String::new();

    loop {
        if cancelled.load(Ordering::SeqCst) {
            if let Some(child) = child.take() {
                let _ = child.kill();
            }
            return Err("Cancelado".into());
        }
        let event = match tokio::time::timeout(Duration::from_millis(250), rx.recv()).await {
            Ok(Some(event)) => event,
            Ok(None) => break,
            Err(_) => continue,
        };
        match event {
            CommandEvent::Stdout(bytes) => {
                for line in String::from_utf8_lossy(&bytes).lines() {
                    if let Some(us) = parse_out_time_us(line).filter(|us| *us > 0) {
                        on_out_ms(us / 1000);
                    }
                }
            }
            CommandEvent::Stderr(bytes) => {
                stderr.push_str(&String::from_utf8_lossy(&bytes));
                stderr.push('\n');
                if stderr.len() > 64 * 1024 {
                    let cut = stderr.len() - 32 * 1024;
                    let cut = (cut..stderr.len())
                        .find(|i| stderr.is_char_boundary(*i))
                        .unwrap_or(0);
                    stderr.drain(..cut);
                }
            }
            CommandEvent::Terminated(payload) => {
                return if payload.code == Some(0) {
                    Ok(())
                } else {
                    Err(useful_ffmpeg_error(&stderr))
                };
            }
            CommandEvent::Error(err) => return Err(err),
            _ => {}
        }
    }
    Err(useful_ffmpeg_error(&stderr))
}

fn missing_tool_message(bin: &str, err: &str) -> String {
    format!("No se pudo ejecutar {bin}. Coloca los sidecars o ejecuta: npm run fetch-ffmpeg\n{err}")
}

pub(crate) fn useful_ffmpeg_error(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| {
            !l.is_empty()
                && !l.starts_with("ffmpeg version")
                && !l.starts_with("configuration:")
                && !l.starts_with("lib")
                && !l.starts_with("built with")
        })
        .collect();
    let interesting = lines.iter().rev().find(|l| {
        let lower = l.to_lowercase();
        lower.contains("error")
            || lower.contains("invalid")
            || lower.contains("unknown")
            || lower.contains("not found")
            || lower.contains("failed")
            || lower.contains("does not contain")
            || lower.contains("could not")
            || lower.contains("no such")
            || lower.contains("permission")
            || lower.contains("encoder")
            || lower.contains("decoder")
    });
    interesting
        .copied()
        .or_else(|| lines.last().copied())
        .unwrap_or("FFmpeg falló sin un mensaje claro")
        .to_string()
}

fn parse_out_time_us(line: &str) -> Option<i64> {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix("out_time_us=") {
        return rest.parse().ok();
    }
    if let Some(rest) = line.strip_prefix("out_time_ms=") {
        return rest.parse().ok();
    }
    if let Some(rest) = line.strip_prefix("out_time=") {
        return parse_clock_to_us(rest);
    }
    None
}

fn parse_clock_to_us(value: &str) -> Option<i64> {
    let value = value.trim();
    let (hms, frac) = value.split_once('.').unwrap_or((value, "0"));
    let parts: Vec<&str> = hms.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let hours: i64 = parts[0].parse().ok()?;
    let minutes: i64 = parts[1].parse().ok()?;
    let seconds: i64 = parts[2].parse().ok()?;
    let mut frac = frac.to_string();
    while frac.len() < 6 {
        frac.push('0');
    }
    let micros: i64 = frac.chars().take(6).collect::<String>().parse().ok()?;
    Some(((hours * 3600 + minutes * 60 + seconds) * 1_000_000) + micros)
}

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
            return Err("Cancelado".into());
        }
        match event {
            CommandEvent::Stderr(bytes) => {
                let chunk = String::from_utf8_lossy(&bytes);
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

fn emit_progress(
    app: &AppHandle,
    job_id: &str,
    duration_ms: Option<i64>,
    out_us: i64,
    speed: Option<f32>,
    started: Instant,
) {
    let encoded_ms = (out_us / 1000).max(0);
    let elapsed_secs = started.elapsed().as_secs();
    let percent = if let Some(dur) = duration_ms.filter(|d| *d > 0) {
        ((encoded_ms as f32 / dur as f32) * 100.0).clamp(0.0, 99.5)
    } else if encoded_ms > 0 {
        1.0
    } else {
        0.0
    };
    let eta_secs = if let (Some(dur), Some(spd)) = (duration_ms.filter(|d| *d > 0), speed) {
        let remaining_us = (dur * 1000 - out_us).max(0) as f32;
        Some((remaining_us / 1_000_000.0 / spd).max(0.0) as u64)
    } else if percent > 0.8 && elapsed_secs > 0 {
        Some((elapsed_secs as f32 * (100.0 - percent) / percent).max(0.0) as u64)
    } else {
        None
    };
    let _ = app.emit(
        "job-progress",
        JobProgress {
            id: job_id.to_string(),
            percent,
            eta_secs,
            encoded_ms,
            elapsed_secs,
            stage: None,
        },
    );
}

pub fn kill_child(slot: &Arc<Mutex<Option<CommandChild>>>) {
    if let Ok(mut guard) = slot.lock() {
        if let Some(child) = guard.take() {
            let _ = child.kill();
        }
    }
}
