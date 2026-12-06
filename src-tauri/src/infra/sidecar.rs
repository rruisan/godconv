//! Localización y ejecución de los binarios que acompañan a la app.

use std::path::PathBuf;

use tauri::AppHandle;
use tauri_plugin_shell::{process::Command, ShellExt};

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

pub(crate) fn missing_tool_message(bin: &str, err: &str) -> String {
    tr!(
        "No se pudo ejecutar {bin}. Coloca los sidecars o ejecuta: npm run fetch-ffmpeg\n{err}",
        "Could not run {bin}. Add the sidecars or run: npm run fetch-ffmpeg\n{err}"
    )
}
