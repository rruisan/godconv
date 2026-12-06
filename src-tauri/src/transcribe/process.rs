//! Ejecución de los programas del motor de voz (whisper-cli, sherpa-onnx): registro, líneas de
//! salida, cola para el mensaje de error y cancelación.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tauri::AppHandle;
use tauri_plugin_shell::process::{CommandChild, CommandEvent};
use tauri_plugin_shell::ShellExt;

/// De dónde salió una línea.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stream {
    Out,
    Err,
}

/// Lo que importa al terminar: el código y las últimas líneas que no eran progreso.
pub(super) struct Exit {
    pub code: Option<i32>,
    pub tail: String,
}

pub(super) struct Tool<'a> {
    /// Nombre en el registro.
    pub name: &'a str,
    pub exe: &'a Path,
    pub cwd: &'a Path,
    pub args: Vec<String>,
    /// CPU por debajo de lo normal (para lo que no va en la GPU).
    pub low_priority: bool,
}

/// Ejecuta `tool` hasta que termine. `on_line` ve cada línea entera y devuelve `true` si ya la
/// ha usado (progreso, resultados): esas no van a la cola del error.
/// El proceso se registra en `child_slot` para que pausar/borrar pueda matarlo.
pub(super) async fn run_tool(
    app: &AppHandle,
    tool: Tool<'_>,
    cancelled: &AtomicBool,
    child_slot: &Arc<Mutex<Option<CommandChild>>>,
    mut on_line: impl FnMut(Stream, &str) -> bool,
) -> Result<Exit, String> {
    crate::infra::log::process_start(tool.name, &tool.args);
    let (mut rx, child) = app
        .shell()
        .command(tool.exe)
        .current_dir(tool.cwd)
        .args(tool.args)
        .spawn()
        .map_err(|e| {
            let name = tool.name;
            tr!(
                "No se pudo ejecutar {name}: {e}",
                "Could not run {name}: {e}"
            )
        })?;
    if tool.low_priority {
        crate::infra::ffmpeg::lower_priority(child.pid());
    }
    if let Ok(mut slot) = child_slot.lock() {
        *slot = Some(child);
    }

    let mut tail = Tail::default();
    let mut pending_out = String::new();
    let mut pending_err = String::new();
    let mut exit = None;
    let mut terminated = false;
    let mut failure = None;
    while let Some(event) = rx.recv().await {
        if cancelled.load(Ordering::SeqCst) {
            break;
        }
        let (stream, pending, bytes) = match event {
            CommandEvent::Stdout(bytes) => (Stream::Out, &mut pending_out, bytes),
            CommandEvent::Stderr(bytes) => (Stream::Err, &mut pending_err, bytes),
            CommandEvent::Terminated(payload) => {
                exit = payload.code;
                terminated = true;
                break;
            }
            CommandEvent::Error(err) => {
                failure = Some(err);
                break;
            }
            _ => continue,
        };
        pending.push_str(&String::from_utf8_lossy(&bytes));
        // Una línea puede llegar partida en dos eventos: solo se procesa la parte ya cerrada.
        while let Some(end) = pending.find('\n') {
            let line: String = pending.drain(..=end).collect();
            handle_line(tool.name, stream, &line, &mut tail, &mut on_line);
        }
    }
    for (stream, rest) in [(Stream::Out, pending_out), (Stream::Err, pending_err)] {
        if !rest.is_empty() {
            handle_line(tool.name, stream, &rest, &mut tail, &mut on_line);
        }
    }
    if let Ok(mut slot) = child_slot.lock() {
        slot.take();
    }
    crate::infra::log::process_end(tool.name, if terminated { exit } else { None });
    if cancelled.load(Ordering::SeqCst) {
        return Err("Cancelado".into());
    }
    if let Some(err) = failure {
        return Err(err);
    }
    Ok(Exit {
        code: exit,
        tail: tail.text,
    })
}

fn handle_line(
    name: &str,
    stream: Stream,
    raw: &str,
    tail: &mut Tail,
    on_line: &mut impl FnMut(Stream, &str) -> bool,
) {
    let line = raw.trim_end_matches(['\r', '\n']);
    crate::infra::log::process_line(name, line);
    if !on_line(stream, line) && !line.trim().is_empty() {
        tail.push(line.trim());
    }
}

/// Las últimas ~4–8 KB de salida, cortadas siempre por un límite de carácter.
#[derive(Default)]
struct Tail {
    text: String,
}

impl Tail {
    fn push(&mut self, line: &str) {
        self.text.push_str(line);
        self.text.push('\n');
        if self.text.len() > 8_000 {
            let cut = self.text.len() - 4_000;
            let cut = (cut..self.text.len())
                .find(|i| self.text.is_char_boundary(*i))
                .unwrap_or(0);
            self.text.drain(..cut);
        }
    }
}

/// La línea de `tail` que mejor explica un fallo: la última que hable de error.
pub(super) fn useful_error(tail: &str, keywords: &[&str], fallback: &str) -> String {
    tail.lines()
        .rev()
        .find(|l| {
            let lower = l.to_ascii_lowercase();
            keywords.iter().any(|k| lower.contains(k))
        })
        .or_else(|| tail.lines().last())
        .unwrap_or(fallback)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::{useful_error, Tail};

    #[test]
    fn tail_keeps_the_end_on_char_boundaries() {
        let mut tail = Tail::default();
        for i in 0..2_000 {
            tail.push(&format!("línea {i} ñ"));
        }
        assert!(tail.text.len() <= 8_000);
        assert!(tail.text.ends_with("línea 1999 ñ\n"));
    }

    #[test]
    fn picks_the_last_error_line() {
        let tail = "cargando\nerror: no hay memoria\nseguimos\nfin";
        assert_eq!(
            useful_error(tail, &["error"], "nada"),
            "error: no hay memoria"
        );
        assert_eq!(useful_error("solo esto", &["error"], "nada"), "solo esto");
        assert_eq!(useful_error("", &["error"], "nada"), "nada");
    }
}
