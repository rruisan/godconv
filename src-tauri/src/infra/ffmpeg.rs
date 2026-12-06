//! Ejecución genérica de ffmpeg y lectura de su salida de progreso.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::infra::sidecar::{missing_tool_message, sidecar_or_path};
use tauri::AppHandle;
use tauri_plugin_shell::process::{CommandChild, CommandEvent};

/// Ejecuta ffmpeg en segundo plano (prioridad baja) informando de los ms de salida ya
/// escritos; se puede cancelar.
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

    crate::infra::log::process_start("ffmpeg", &full);
    let cmd = sidecar_or_path(app, "ffmpeg")?;
    let (mut rx, child) = cmd
        .args(full)
        .spawn()
        .map_err(|e| missing_tool_message("ffmpeg", &e.to_string()))?;
    lower_priority(child.pid());
    let mut child = Some(child);
    let mut stderr = String::new();

    loop {
        if cancelled.load(Ordering::SeqCst) {
            if let Some(child) = child.take() {
                let _ = child.kill();
            }
            crate::infra::log::process_end("ffmpeg", None);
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
                    crate::infra::log::process_line("ffmpeg", line);
                    if let Some(us) = parse_out_time_us(line).filter(|us| *us > 0) {
                        on_out_ms(us / 1000);
                    }
                }
            }
            CommandEvent::Stderr(bytes) => {
                let chunk = String::from_utf8_lossy(&bytes);
                for line in chunk.lines() {
                    crate::infra::log::process_line("ffmpeg", line);
                }
                stderr.push_str(&chunk);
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
                let code = payload.code.unwrap_or(1);
                crate::infra::log::process_end("ffmpeg", Some(code));
                return if code == 0 {
                    Ok(())
                } else {
                    Err(useful_ffmpeg_error(&stderr))
                };
            }
            CommandEvent::Error(err) => {
                crate::infra::log::process_end("ffmpeg", None);
                return Err(err);
            }
            _ => {}
        }
    }
    crate::infra::log::process_end("ffmpeg", Some(1));
    Err(useful_ffmpeg_error(&stderr))
}

/// Por debajo de lo normal: usa la CPU que sobre sin quitársela a lo que el usuario
/// tiene delante. Si no se puede cambiar, sigue con la prioridad normal.
pub(crate) fn lower_priority(pid: u32) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, SetPriorityClass, BELOW_NORMAL_PRIORITY_CLASS, PROCESS_SET_INFORMATION,
    };
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_SET_INFORMATION, false, pid) {
            let _ = SetPriorityClass(handle, BELOW_NORMAL_PRIORITY_CLASS);
            let _ = CloseHandle(handle);
        }
    }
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
        .unwrap_or(tr_str!(
            "FFmpeg falló sin un mensaje claro",
            "FFmpeg failed without a clear message"
        ))
        .to_string()
}

pub(crate) fn parse_out_time_us(line: &str) -> Option<i64> {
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

pub(crate) fn parse_clock_to_us(value: &str) -> Option<i64> {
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

pub fn kill_child(slot: &Arc<Mutex<Option<CommandChild>>>) {
    if let Ok(mut guard) = slot.lock() {
        if let Some(child) = guard.take() {
            let _ = child.kill();
        }
    }
}
