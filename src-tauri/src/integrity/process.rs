//! Ejecuta ffprobe/ffmpeg leyendo su salida línea a línea mientras corre, a prioridad
//! baja y con cancelación. Las salidas largas (cientos de miles de líneas de paquetes)
//! se procesan al vuelo, sin guardarlas en memoria.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::AppHandle;
use tauri_plugin_shell::process::CommandEvent;

use crate::infra::ffmpeg::lower_priority;
use crate::infra::sidecar::{missing_tool_message, sidecar_or_path};

pub(crate) const CANCELLED: &str = "Cancelado";

pub(crate) enum Line<'a> {
    Out(&'a str),
    Err(&'a str),
}

/// Junta trozos de salida en líneas completas (un trozo puede cortar una línea).
#[derive(Default)]
struct LineBuffer {
    pending: String,
}

impl LineBuffer {
    fn feed(&mut self, bytes: &[u8], mut each: impl FnMut(&str)) {
        self.pending.push_str(&String::from_utf8_lossy(bytes));
        while let Some(pos) = self.pending.find('\n') {
            let line: String = self.pending.drain(..=pos).collect();
            let line = line.trim_end_matches(['\r', '\n']);
            if !line.is_empty() {
                each(line);
            }
        }
        // Una línea sin fin de 1 MB es basura: se descarta para no crecer sin límite.
        if self.pending.len() > 1 << 20 {
            self.pending.clear();
        }
    }

    fn flush(&mut self, mut each: impl FnMut(&str)) {
        let rest = std::mem::take(&mut self.pending);
        let rest = rest.trim();
        if !rest.is_empty() {
            each(rest);
        }
    }
}

/// Devuelve el código de salida. `Err` si no arranca o se cancela.
pub(crate) async fn run_streaming(
    app: &AppHandle,
    bin: &str,
    args: Vec<String>,
    cancelled: &AtomicBool,
    mut on_line: impl FnMut(Line<'_>),
) -> Result<i32, String> {
    crate::infra::log::process_start(bin, &args);
    let cmd = sidecar_or_path(app, bin)?;
    let (mut rx, child) = cmd
        .args(args)
        .spawn()
        .map_err(|e| missing_tool_message(bin, &e.to_string()))?;
    lower_priority(child.pid());
    let mut child = Some(child);
    let mut out = LineBuffer::default();
    let mut err = LineBuffer::default();

    loop {
        if cancelled.load(Ordering::SeqCst) {
            if let Some(child) = child.take() {
                let _ = child.kill();
            }
            crate::infra::log::process_end(bin, None);
            return Err(CANCELLED.into());
        }
        let event = match tokio::time::timeout(Duration::from_millis(250), rx.recv()).await {
            Ok(Some(event)) => event,
            Ok(None) => break,
            Err(_) => continue,
        };
        match event {
            CommandEvent::Stdout(bytes) => out.feed(&bytes, |l| on_line(Line::Out(l))),
            CommandEvent::Stderr(bytes) => err.feed(&bytes, |l| on_line(Line::Err(l))),
            CommandEvent::Terminated(payload) => {
                out.flush(|l| on_line(Line::Out(l)));
                err.flush(|l| on_line(Line::Err(l)));
                let code = payload.code.unwrap_or(1);
                crate::infra::log::process_end(bin, Some(code));
                return Ok(code);
            }
            CommandEvent::Error(e) => {
                crate::infra::log::process_end(bin, None);
                return Err(e);
            }
            _ => {}
        }
    }
    out.flush(|l| on_line(Line::Out(l)));
    err.flush(|l| on_line(Line::Err(l)));
    crate::infra::log::process_end(bin, Some(1));
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::LineBuffer;

    #[test]
    fn joins_lines_split_across_chunks() {
        let mut buf = LineBuffer::default();
        let mut lines = Vec::new();
        buf.feed(b"stream_index=0|pts", |l| lines.push(l.to_string()));
        buf.feed(b"_time=1\r\nstream_index=1\nstr", |l| {
            lines.push(l.to_string())
        });
        buf.flush(|l| lines.push(l.to_string()));
        assert_eq!(
            lines,
            vec!["stream_index=0|pts_time=1", "stream_index=1", "str"]
        );
    }
}
