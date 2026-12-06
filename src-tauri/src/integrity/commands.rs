//! Comprobación a petición del usuario de archivos o carpetas sueltos.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::integrity::check::{check_file, kind_of_path, CheckOptions};
use crate::integrity::model::{Depth, FileKind, IntegrityReport};

static BATCHES: LazyLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = LazyLock::new(Mutex::default);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CheckProgress {
    batch: String,
    index: usize,
    total: usize,
    path: String,
    stage: String,
    percent: Option<u32>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CheckResult {
    batch: String,
    index: usize,
    total: usize,
    report: IntegrityReport,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CheckDone {
    batch: String,
    cancelled: bool,
    checked: usize,
}

/// Archivos comprobables dentro de las rutas pedidas (las carpetas se recorren enteras).
fn expand(paths: &[String]) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: u32) {
        if depth > 12 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        children.sort();
        for child in children {
            let hidden = child
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with('.') || n.contains(".godtmp."));
            if hidden {
                continue;
            }
            if child.is_dir() {
                walk(&child, out, depth + 1);
            } else if kind_of_path(&child) != FileKind::Other {
                out.push(child);
            }
        }
    }
    let mut out = Vec::new();
    for raw in paths {
        let path = PathBuf::from(raw.trim());
        if path.is_dir() {
            walk(&path, &mut out, 0);
        } else if path.is_file() {
            out.push(path);
        }
    }
    out.dedup();
    out
}

/// Empieza a comprobar; los resultados llegan como eventos `integrity://…`.
/// Devuelve el id de la tanda (para cancelarla).
#[tauri::command]
pub async fn integrity_check(
    app: AppHandle,
    paths: Vec<String>,
    depth: String,
    force: Option<bool>,
) -> Result<String, String> {
    let files = expand(&paths);
    if files.is_empty() {
        return Err(tr!(
            "No hay vídeos, audios ni subtítulos que comprobar ahí.",
            "There are no videos, audio files or subtitles to check there."
        ));
    }
    let depth = Depth::parse(&depth);
    let batch = uuid::Uuid::new_v4().to_string();
    let cancelled = Arc::new(AtomicBool::new(false));
    BATCHES
        .lock()
        .map_err(|_| tr!("Estado interno bloqueado", "Internal state locked"))?
        .insert(batch.clone(), cancelled.clone());
    let id = batch.clone();
    tauri::async_runtime::spawn(async move {
        let total = files.len();
        let opts = CheckOptions {
            depth,
            force: force.unwrap_or(false),
            ..Default::default()
        };
        let mut checked = 0;
        for (index, file) in files.iter().enumerate() {
            if cancelled.load(Ordering::SeqCst) {
                break;
            }
            let path = file.to_string_lossy().into_owned();
            let app_progress = app.clone();
            let (b, p) = (id.clone(), path.clone());
            let on_progress = move |stage: &str, percent: Option<u32>| {
                let _ = app_progress.emit(
                    "integrity://progress",
                    CheckProgress {
                        batch: b.clone(),
                        index,
                        total,
                        path: p.clone(),
                        stage: stage.to_string(),
                        percent,
                    },
                );
            };
            match check_file(&app, file, &opts, &cancelled, &on_progress).await {
                Ok(report) => {
                    checked += 1;
                    tracing::info!(
                        path = %report.path,
                        verdict = ?report.verdict,
                        ms = report.elapsed_ms,
                        "integridad comprobada: {}",
                        report.summary
                    );
                    let _ = app.emit(
                        "integrity://report",
                        CheckResult {
                            batch: id.clone(),
                            index,
                            total,
                            report,
                        },
                    );
                }
                Err(_) => break,
            }
        }
        if let Ok(mut batches) = BATCHES.lock() {
            batches.remove(&id);
        }
        let _ = app.emit(
            "integrity://done",
            CheckDone {
                batch: id,
                cancelled: cancelled.load(Ordering::SeqCst),
                checked,
            },
        );
    });
    Ok(batch)
}

#[tauri::command]
pub async fn integrity_cancel(batch: String) -> Result<(), String> {
    if let Ok(batches) = BATCHES.lock() {
        if let Some(flag) = batches.get(&batch) {
            flag.store(true, Ordering::SeqCst);
        }
    }
    Ok(())
}
