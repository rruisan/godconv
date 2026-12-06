//! Comprobación de integridad de las descargas completas.
//!
//! 1. **Piezas** (solo torrents): se releen todas las piezas elegidas y se comparan con el
//!    `.torrent`. Si alguna no cuadra, el torrent se repara solo (se vuelven a bajar esas
//!    piezas) y la comprobación se repite al terminar. La extracción de pistas espera a
//!    este paso: no tiene sentido sacar pistas de un archivo que va a cambiar.
//! 2. **Archivos**: cada vídeo, audio y subtítulo se revisa con `integrity::check_file`.
//!    Si las piezas cuadran y aun así un vídeo sale dañado, el daño viene del archivo
//!    publicado, no de la descarga, y así se dice.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager};

use crate::app::AppState;
use crate::downloads::completion::download_fully_complete;
use crate::downloads::files::{is_sample_file, scan_output_files};
use crate::downloads::hub::DownloadHub;
use crate::downloads::model::{DownloadIntegrity, DownloadItem, PieceSummary};
use crate::downloads::torrent::verify::{repair_torrent, torrent_pieces};
use crate::integrity::{self, CheckOptions, Depth, FileKind, IntegrityReport, Verdict};
use crate::tracks;

/// Cuántas reparaciones automáticas se intentan antes de dar el torrent por dañado.
const MAX_REPAIRS: u32 = 2;

#[derive(Default)]
struct ControlInner {
    cancelled: AtomicBool,
    active: AtomicBool,
    state: Mutex<ControlState>,
}

#[derive(Default, Clone)]
struct ControlState {
    phase: Option<String>,
    stage: Option<String>,
    percent: Option<u32>,
    current: Option<u32>,
    total: Option<u32>,
}

/// Mando de un trabajo de comprobación vivo: avance para la interfaz y cancelación.
#[derive(Clone, Default)]
pub(crate) struct VerifyControl {
    inner: Arc<ControlInner>,
}

impl VerifyControl {
    pub(crate) fn cancel(&self) {
        self.inner.cancelled.store(true, Ordering::SeqCst);
    }

    fn cancelled(&self) -> &AtomicBool {
        &self.inner.cancelled
    }

    fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::SeqCst)
    }

    fn same(&self, other: &VerifyControl) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }

    fn with_state(&self, f: impl FnOnce(&mut ControlState)) {
        if let Ok(mut state) = self.inner.state.lock() {
            f(&mut state);
        }
    }

    fn set_phase(&self, phase: &str) {
        self.with_state(|s| {
            s.phase = Some(phase.into());
            s.percent = None;
        });
    }

    fn set_stage(&self, stage: &str, percent: Option<u32>) {
        self.with_state(|s| {
            s.stage = Some(stage.into());
            s.percent = percent;
        });
    }

    fn set_file(&self, current: u32, total: u32) {
        self.with_state(|s| {
            s.current = Some(current);
            s.total = Some(total);
        });
    }

    fn snapshot(&self) -> ControlState {
        self.inner
            .state
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    /// Espera a que el trabajo suelte los archivos (ffmpeg muere al cancelar).
    pub(crate) async fn wait_idle(&self, limit: Duration) {
        let start = std::time::Instant::now();
        while self.inner.active.load(Ordering::SeqCst) && start.elapsed() < limit {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

struct ActiveGuard(Arc<ControlInner>);

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.0.active.store(false, Ordering::SeqCst);
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Clave estable de una descarga: el hash del torrent (el id se reutiliza), o el id y la
/// URL de una descarga web.
pub(crate) fn integrity_key(item: &DownloadItem) -> String {
    if item.kind == "torrent" {
        item.info_hash.to_ascii_lowercase()
    } else {
        format!("{}|{}", item.id, item.source)
    }
}

fn item_ready(item: &DownloadItem) -> bool {
    if item.kind == "torrent" {
        download_fully_complete(item) && item.status != "missing"
    } else {
        item.status == "done"
    }
}

fn new_record(key: &str, status: &str) -> DownloadIntegrity {
    DownloadIntegrity {
        key: key.to_string(),
        status: status.into(),
        depth: Depth::Standard,
        ..Default::default()
    }
}

impl DownloadHub {
    pub(crate) fn load_integrity(&mut self, path: PathBuf) {
        self.integrity_bootstrap = !path.is_file();
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(map) = serde_json::from_str::<HashMap<String, DownloadIntegrity>>(&raw) {
                self.integrity = map;
            }
        }
        // Lo que se cortó al cerrar la app vuelve a la cola.
        for rec in self.integrity.values_mut() {
            if rec.status == "checking" {
                rec.status = "pending".into();
            }
            rec.phase = None;
            rec.stage = None;
            rec.percent = None;
            rec.current = None;
            rec.total = None;
        }
        self.integrity_path = path;
        if self.integrity_bootstrap {
            self.save_integrity();
        }
    }

    pub(super) fn save_integrity(&self) {
        if self.integrity_path.as_os_str().is_empty() {
            return;
        }
        if let Some(parent) = self.integrity_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.integrity) {
            let tmp = self.integrity_path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &self.integrity_path);
            }
        }
    }

    /// La extracción de pistas espera mientras falte comprobar o reparar las piezas.
    pub(super) fn verify_blocks_extract(&self, info_hash: &str) -> bool {
        self.integrity
            .get(&info_hash.to_ascii_lowercase())
            .is_some_and(|rec| match rec.status.as_str() {
                "pending" | "repairing" => true,
                "checking" => rec.phase.as_deref() != Some("media"),
                _ => false,
            })
    }

    pub(crate) fn forget_integrity(&mut self, key_or_prefix: &str) {
        let keys: Vec<String> = self
            .integrity
            .keys()
            .filter(|k| *k == key_or_prefix || k.starts_with(key_or_prefix))
            .cloned()
            .collect();
        for key in &keys {
            self.integrity.remove(key);
            if let Some(ctl) = self.integrity_controls.remove(key) {
                ctl.cancel();
            }
        }
        if !keys.is_empty() {
            self.save_integrity();
        }
    }
}

/// Corta la comprobación de un torrent y espera a que suelte los archivos.
pub(crate) async fn stop_verify(state: &AppState, hash: Option<&str>) {
    let Some(hash) = hash else {
        return;
    };
    let control = {
        let hub = state.downloads.lock().await;
        hub.integrity_controls
            .get(&hash.to_ascii_lowercase())
            .cloned()
    };
    if let Some(control) = control {
        control.cancel();
        control.wait_idle(Duration::from_secs(5)).await;
    }
}

/// Lo que ve la interfaz de cada descarga.
pub(crate) fn apply_integrity(item: &mut DownloadItem, hub: &DownloadHub) {
    let key = integrity_key(item);
    if key.is_empty() || key == "|" {
        return;
    }
    let Some(rec) = hub.integrity.get(&key) else {
        if item_ready(item) {
            item.integrity = Some(new_record(&key, "idle"));
        }
        return;
    };
    let mut shown = rec.clone();
    if let Some(ctl) = hub.integrity_controls.get(&key) {
        let live = ctl.snapshot();
        shown.phase = live.phase;
        shown.stage = live.stage;
        shown.percent = live.percent;
        shown.current = live.current;
        shown.total = live.total;
    }
    item.integrity = Some(shown);
}

/// Una sola comprobación a la vez: decodificar ocupa la CPU y el disco.
static VERIFY_SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

/// Pone en marcha las comprobaciones pendientes de las descargas completas.
pub(crate) async fn kick_verifications(app: &AppHandle, items: &[DownloadItem]) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let mut to_start = Vec::new();
    {
        let mut hub = state.downloads.lock().await;
        let bootstrap = hub.integrity_bootstrap && hub.api.is_some();
        let mut changed = false;
        for item in items.iter().filter(|item| item_ready(item)) {
            let key = integrity_key(item);
            if key.is_empty() || key == "|" {
                continue;
            }
            if !hub.integrity.contains_key(&key) {
                // Sin comprobación automática queda ofrecida, como lo ya descargado.
                let auto = hub.auto_verify.filter(|_| !bootstrap);
                let mut rec = new_record(&key, if auto.is_some() { "pending" } else { "idle" });
                rec.depth = auto.or(hub.auto_verify).unwrap_or_default();
                hub.integrity.insert(key.clone(), rec);
                changed = true;
            }
            let pending = hub
                .integrity
                .get(&key)
                .is_some_and(|r| r.status == "pending");
            if !pending || hub.integrity_controls.contains_key(&key) {
                continue;
            }
            // Mientras se descomprime algo suyo, aún no está todo en disco.
            let dir = Path::new(&item.output_dir);
            let unpacking = item.kind == "torrent"
                && hub.unpacking.iter().any(|p| Path::new(p).starts_with(dir));
            if unpacking {
                continue;
            }
            let control = VerifyControl::default();
            control.set_stage(tr_str!("En cola", "Queued"), None);
            hub.integrity_controls.insert(key.clone(), control.clone());
            if let Some(rec) = hub.integrity.get_mut(&key) {
                rec.status = "checking".into();
                rec.error = None;
                rec.phase = Some(
                    if item.kind == "torrent" {
                        "pieces"
                    } else {
                        "media"
                    }
                    .into(),
                );
            }
            changed = true;
            to_start.push((item.clone(), key, control));
        }
        if bootstrap {
            hub.integrity_bootstrap = false;
        }
        if changed {
            hub.save_integrity();
        }
    }
    for (item, key, control) in to_start {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            run_verify_job(app, item, key, control).await;
        });
    }
}

/// Lo que se apunta en el registro al acabar (o al pasar a reparar).
struct Finished {
    status: &'static str,
    verdict: Option<Verdict>,
    summary: Option<String>,
    error: Option<String>,
    pieces: Option<PieceSummary>,
    repaired: bool,
}

async fn run_verify_job(app: AppHandle, item: DownloadItem, key: String, control: VerifyControl) {
    control.set_stage(tr_str!("En cola", "Queued"), None);
    let _permit = VERIFY_SLOT.acquire().await.ok();
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    if control.is_cancelled() {
        finish_record(&state, &key, &control, cancelled_result()).await;
        return;
    }
    control.inner.active.store(true, Ordering::SeqCst);
    let _active = ActiveGuard(control.inner.clone());
    let (depth, repairs, force, extracted) = {
        let hub = state.downloads.lock().await;
        let rec = hub.integrity.get(&key);
        (
            rec.map(|r| r.depth).unwrap_or_default(),
            rec.map(|r| r.repairs).unwrap_or(0),
            rec.is_some_and(|r| r.force),
            hub.extracts
                .get(&item.info_hash)
                .map(|r| r.extracted_files.clone())
                .unwrap_or_default(),
        )
    };
    tracing::info!(name = %item.name, ?depth, "comprobando la integridad de la descarga");

    // 1. Piezas del torrent.
    let mut pieces: Option<PieceSummary> = None;
    if item.kind == "torrent" {
        control.set_phase("pieces");
        match check_torrent_pieces(&state, &item, &control).await {
            Ok(Some(summary)) => {
                if summary.bad > 0 && repairs < MAX_REPAIRS {
                    let result = repair(&state, &item, &key, &control, summary).await;
                    finish_record(&state, &key, &control, result).await;
                    return;
                }
                pieces = Some(summary);
            }
            Ok(None) => {}
            Err(err) if control.is_cancelled() => {
                let _ = err;
                finish_record(&state, &key, &control, cancelled_result()).await;
                return;
            }
            Err(err) => {
                tracing::warn!(name = %item.name, error = %err, "no se pudieron comprobar las piezas");
            }
        }
    }

    // 2. Archivos.
    control.set_phase("media");
    {
        let mut hub = state.downloads.lock().await;
        if let Some(rec) = hub.integrity.get_mut(&key) {
            rec.phase = Some("media".into());
            rec.files.clear();
            rec.pieces = pieces.clone();
        }
    }
    let files = media_files(&item, &extracted);
    let total = files.len() as u32;
    let mut reports: Vec<IntegrityReport> = Vec::new();
    let mut durations: Vec<(String, f64)> = Vec::new();
    for (i, (path, expected_size)) in files.iter().enumerate() {
        if control.is_cancelled() {
            break;
        }
        control.set_file(i as u32 + 1, total);
        let kind = integrity::kind_of_path(path);
        let expected_duration = if kind == FileKind::Subtitle {
            duration_for_subtitle(path, &durations)
        } else {
            None
        };
        let opts = CheckOptions {
            depth,
            expected_size: *expected_size,
            expected_duration,
            force,
        };
        let ctl = control.clone();
        let on_progress = move |stage: &str, pct: Option<u32>| ctl.set_stage(stage, pct);
        match integrity::check_file(&app, path, &opts, control.cancelled(), &on_progress).await {
            Ok(report) => {
                if let (Some(d), Some(stem)) = (report.duration_secs, stem_of(path)) {
                    if report.kind == FileKind::Video {
                        durations.push((stem, d));
                    }
                }
                if report.verdict >= Verdict::Warning {
                    tracing::warn!(file = %report.path, verdict = ?report.verdict, "{}", report.summary);
                }
                let mut hub = state.downloads.lock().await;
                if let Some(rec) = hub.integrity.get_mut(&key) {
                    rec.files.push(report.clone());
                }
                reports.push(report);
            }
            Err(_) => break,
        }
    }
    if control.is_cancelled() {
        finish_record(&state, &key, &control, cancelled_result()).await;
        return;
    }
    let result = summarize_download(&reports, pieces, repairs);
    finish_record(&state, &key, &control, result).await;
}

fn cancelled_result() -> Finished {
    Finished {
        status: "error",
        verdict: None,
        summary: None,
        error: Some(tr!("Comprobación cancelada.", "Check cancelled.")),
        pieces: None,
        repaired: false,
    }
}

async fn check_torrent_pieces(
    state: &AppState,
    item: &DownloadItem,
    control: &VerifyControl,
) -> Result<Option<PieceSummary>, String> {
    let Some(api) = state.downloads.lock().await.api.clone() else {
        return Ok(None);
    };
    let plan = torrent_pieces(&api, item.engine_id)?;
    if plan.pieces.is_empty() {
        return Ok(None);
    }
    let turn = crate::infra::throttle::take_turn(&plan.output_dir, 0, control.cancelled(), |why| {
        control.set_stage(why, None)
    })
    .await;
    let Some(_turn) = turn else {
        return Err("Cancelado".into());
    };
    control.set_stage(
        tr_str!(
            "Comprobando las piezas del torrent",
            "Checking torrent pieces"
        ),
        Some(0),
    );
    let ctl = control.clone();
    let result = tokio::task::spawn_blocking(move || {
        let progress = |done: u64, total: u64| {
            let pct = if total == 0 {
                100
            } else {
                ((done as f64 / total as f64) * 100.0) as u32
            };
            ctl.set_stage(
                tr_str!(
                    "Comprobando las piezas del torrent",
                    "Checking torrent pieces"
                ),
                Some(pct.min(99)),
            );
        };
        integrity::check_pieces(&plan.layout, &plan.pieces, ctl.cancelled(), &progress)
    })
    .await
    .map_err(|e| {
        tr!(
            "La comprobación de piezas se interrumpió: {e}",
            "The piece check was interrupted: {e}"
        )
    })??;
    tracing::info!(
        name = %item.name,
        checked = result.checked,
        bad = result.bad.len(),
        unverifiable = result.unverifiable,
        "piezas comprobadas"
    );
    Ok(Some(PieceSummary {
        checked: result.checked,
        bad: result.bad.len() as u32,
        unverifiable: result.unverifiable,
        bad_files: result.bad_files,
    }))
}

async fn repair(
    state: &AppState,
    item: &DownloadItem,
    key: &str,
    control: &VerifyControl,
    summary: PieceSummary,
) -> Finished {
    let api = state.downloads.lock().await.api.clone();
    let Some(api) = api else {
        return Finished {
            status: "error",
            verdict: Some(Verdict::Damaged),
            summary: Some(bad_pieces_text(&summary)),
            error: Some(tr!(
                "El motor de torrents no está listo para repararlo.",
                "The torrent engine is not ready to repair it."
            )),
            pieces: Some(summary),
            repaired: false,
        };
    };
    control.set_stage(
        tr_str!(
            "Volviendo a descargar las piezas dañadas",
            "Downloading the damaged pieces again"
        ),
        None,
    );
    {
        let mut hub = state.downloads.lock().await;
        if let Some(rec) = hub.integrity.get_mut(key) {
            rec.status = "repairing".into();
            rec.pieces = Some(summary.clone());
        }
        hub.save_integrity();
    }
    // Lo que se sabía de esos archivos ya no vale.
    for (name, _) in &summary.bad_files {
        integrity::forget_cached(&tracks::torrent_file_path(&item.output_dir, name));
    }
    tracing::warn!(name = %item.name, bad = summary.bad, "piezas dañadas en disco: reparando");
    match repair_torrent(&api, item.engine_id).await {
        Ok(_) => Finished {
            status: "pending",
            verdict: None,
            summary: Some(tr!(
                "{} — se están volviendo a descargar; se comprobará otra vez al terminar",
                "{} — downloading them again; it will be checked again when done",
                bad_pieces_text(&summary)
            )),
            error: None,
            pieces: Some(summary),
            repaired: true,
        },
        Err(err) => Finished {
            status: "error",
            verdict: Some(Verdict::Damaged),
            summary: Some(bad_pieces_text(&summary)),
            error: Some(err),
            pieces: Some(summary),
            repaired: false,
        },
    }
}

fn bad_pieces_text(summary: &PieceSummary) -> String {
    let files: Vec<&str> = summary
        .bad_files
        .iter()
        .take(3)
        .map(|(name, _)| name.rsplit('/').next().unwrap_or(name))
        .collect();
    let mut text = tr!(
        "{} de {} piezas no coinciden con el torrent",
        "{} of {} pieces don't match the torrent",
        summary.bad,
        summary.checked
    );
    if !files.is_empty() {
        text.push_str(&format!(" ({})", files.join(", ")));
    }
    text
}

async fn finish_record(state: &AppState, key: &str, control: &VerifyControl, result: Finished) {
    let mut hub = state.downloads.lock().await;
    let current = hub
        .integrity_controls
        .get(key)
        .is_some_and(|c| c.same(control));
    if !current {
        return;
    }
    hub.integrity_controls.remove(key);
    if let Some(rec) = hub.integrity.get_mut(key) {
        rec.status = result.status.into();
        rec.verdict = result.verdict;
        rec.summary = result.summary;
        rec.error = result.error;
        if result.pieces.is_some() {
            rec.pieces = result.pieces;
        }
        if result.repaired {
            rec.repairs += 1;
        }
        if result.status != "pending" {
            rec.force = false;
            rec.checked_at = Some(now_secs());
        }
        rec.phase = None;
        rec.stage = None;
        rec.percent = None;
        rec.current = None;
        rec.total = None;
    }
    hub.save_integrity();
}

fn summarize_download(
    reports: &[IntegrityReport],
    pieces: Option<PieceSummary>,
    repairs: u32,
) -> Finished {
    let files_verdict = reports
        .iter()
        .map(|r| r.verdict)
        .max()
        .unwrap_or(Verdict::Ok);
    let pieces_bad = pieces.as_ref().is_some_and(|p| p.bad > 0);
    let pieces_ok = pieces.as_ref().is_some_and(|p| p.bad == 0 && p.checked > 0);
    let verdict = if pieces_bad {
        files_verdict.max(Verdict::Damaged)
    } else {
        files_verdict
    };
    let bad: Vec<&IntegrityReport> = reports.iter().filter(|r| r.is_bad()).collect();
    let warned = reports
        .iter()
        .filter(|r| r.verdict == Verdict::Warning)
        .count();
    let n = reports.len();
    let mut parts = Vec::new();
    if let Some(p) = pieces.as_ref().filter(|p| p.bad > 0) {
        parts.push(tr!(
            "{} tras {repairs} reparaciones",
            "{} after {repairs} repairs",
            bad_pieces_text(p)
        ));
    }
    if n == 0 {
        parts.push(tr!(
            "No había vídeos, audios ni subtítulos que revisar",
            "There were no videos, audio files or subtitles to check"
        ));
    } else if bad.is_empty() {
        let mut text = if warned == 0 {
            if n == 1 {
                tr!("{n} archivo sin problemas", "{n} file with no problems")
            } else {
                tr!("{n} archivos sin problemas", "{n} files with no problems")
            }
        } else {
            tr!(
                "{n} archivos revisados, {warned} con avisos menores",
                "{n} files checked, {warned} with minor warnings"
            )
        };
        if pieces_ok {
            text.push_str(tr_str!(
                " · idéntico al torrent publicado",
                " · identical to the published torrent"
            ));
        }
        if repairs > 0 && !pieces_bad {
            text.push_str(&if repairs == 1 {
                tr!(
                    " · reparado ({repairs} vez)",
                    " · repaired ({repairs} time)"
                )
            } else {
                tr!(
                    " · reparado ({repairs} veces)",
                    " · repaired ({repairs} times)"
                )
            });
        }
        parts.push(text);
    } else {
        let names: Vec<&str> = bad.iter().take(3).map(|r| r.name.as_str()).collect();
        let more = bad.len().saturating_sub(names.len());
        let more = if more > 0 {
            tr!(" y {more} más", " and {more} more")
        } else {
            String::new()
        };
        let mut text = tr!(
            "{} de {n} archivos dañados: {}{}",
            "{} of {n} files damaged: {}{}",
            bad.len(),
            names.join(", "),
            more
        );
        if pieces_ok {
            text.push_str(tr_str!(
                ". Las piezas coinciden con el torrent: el daño viene del archivo publicado, \
                 no de la descarga",
                ". The pieces match the torrent: the damage comes from the published file, \
                 not from the download"
            ));
        }
        parts.push(text);
    }
    Finished {
        status: "done",
        verdict: Some(verdict),
        summary: Some(parts.join(" · ")),
        error: None,
        pieces,
        repaired: false,
    }
}

fn stem_of(path: &Path) -> Option<String> {
    path.file_stem().map(|s| s.to_string_lossy().to_lowercase())
}

/// Un subtítulo `Ep01.es.srt` es del vídeo `Ep01.mkv`: se compara con su duración.
fn duration_for_subtitle(path: &Path, durations: &[(String, f64)]) -> Option<f64> {
    let stem = stem_of(path)?;
    durations
        .iter()
        .filter(|(video, _)| stem.starts_with(video.as_str()))
        .max_by_key(|(video, _)| video.len())
        .map(|(_, d)| *d)
}

/// Vídeos, audios y subtítulos de la descarga (primero los vídeos, para saber sus duraciones),
/// con el tamaño que deberían tener si se sabe.
fn media_files(item: &DownloadItem, extracted: &[String]) -> Vec<(PathBuf, Option<u64>)> {
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<(PathBuf, Option<u64>)> = Vec::new();
    let skip = |path: &Path| {
        let name = path.to_string_lossy();
        is_sample_file(&name)
            || name.contains(".godtmp.")
            || name.contains(crate::downloads::torrent::SPILL_MARKER)
            || extracted.iter().any(|e| Path::new(e) == path)
    };
    for file in &item.files {
        if item.kind == "torrent" && !file.included {
            continue;
        }
        let path = if Path::new(&file.name).is_absolute() {
            PathBuf::from(&file.name)
        } else {
            tracks::torrent_file_path(&item.output_dir, &file.name)
        };
        if !path.is_file() || skip(&path) || integrity::kind_of_path(&path) == FileKind::Other {
            continue;
        }
        let expected = (item.kind == "torrent" && file.length > 0).then_some(file.length);
        if seen.insert(path.clone()) {
            out.push((path, expected));
        }
    }
    // Lo que salió de los comprimidos del torrent (su carpeta es solo suya).
    if item.kind == "torrent" {
        for path in scan_output_files(Path::new(&item.output_dir)) {
            let kind = integrity::kind_of_path(&path);
            if matches!(kind, FileKind::Video | FileKind::Audio)
                && !skip(&path)
                && seen.insert(path.clone())
            {
                out.push((path, None));
            }
        }
    }
    let rank = |path: &Path| match integrity::kind_of_path(path) {
        FileKind::Video => 0,
        FileKind::Audio => 1,
        _ => 2,
    };
    out.sort_by(|a, b| rank(&a.0).cmp(&rank(&b.0)).then(a.0.cmp(&b.0)));
    out
}

/// El usuario pide (o repite) la comprobación de una descarga.
pub(crate) async fn request_verify(
    state: &AppState,
    key: &str,
    depth: Depth,
) -> Result<(), String> {
    let mut hub = state.downloads.lock().await;
    if let Some(ctl) = hub.integrity_controls.remove(key) {
        ctl.cancel();
    }
    let rec = hub
        .integrity
        .entry(key.to_string())
        .or_insert_with(|| new_record(key, "pending"));
    rec.status = "pending".into();
    rec.depth = depth;
    rec.force = true;
    rec.repairs = 0;
    rec.files.clear();
    rec.pieces = None;
    rec.verdict = None;
    rec.summary = None;
    rec.error = None;
    hub.save_integrity();
    Ok(())
}

pub(crate) async fn cancel_verify(state: &AppState, key: &str) -> Result<(), String> {
    let mut hub = state.downloads.lock().await;
    if let Some(ctl) = hub.integrity_controls.get(key) {
        ctl.cancel();
    } else if let Some(rec) = hub.integrity.get_mut(key) {
        if rec.status == "pending" {
            rec.status = "idle".into();
            hub.save_integrity();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integrity::{Depth, FileKind};

    fn report(name: &str, verdict: Verdict) -> IntegrityReport {
        IntegrityReport {
            path: format!("C:/x/{name}"),
            name: name.into(),
            kind: FileKind::Video,
            verdict,
            depth: Depth::Standard,
            duration_secs: Some(100.0),
            size: 1,
            issues: Vec::new(),
            summary: String::new(),
            checked_at: 0,
            elapsed_ms: 0,
        }
    }

    #[test]
    fn says_when_the_damage_comes_from_the_published_file() {
        let pieces = PieceSummary {
            checked: 100,
            ..Default::default()
        };
        let result = summarize_download(
            &[
                report("E01.mkv", Verdict::Ok),
                report("E02.mkv", Verdict::Damaged),
            ],
            Some(pieces),
            0,
        );
        assert_eq!(result.verdict, Some(Verdict::Damaged));
        let text = result.summary.unwrap();
        assert!(
            text.starts_with("1 de 2 archivos dañados: E02.mkv"),
            "{text}"
        );
        assert!(text.contains("archivo publicado"));
    }

    #[test]
    fn remaining_bad_pieces_make_the_download_damaged() {
        let pieces = PieceSummary {
            checked: 10,
            bad: 2,
            unverifiable: 0,
            bad_files: vec![("S1/E03.mkv".into(), 2)],
        };
        let result = summarize_download(&[report("E03.mkv", Verdict::Ok)], Some(pieces), 2);
        assert_eq!(result.verdict, Some(Verdict::Damaged));
        assert!(result.summary.unwrap().contains("2 de 10 piezas"));
    }

    #[test]
    fn summarizes_in_english() {
        crate::i18n::tests::english();
        let pieces = PieceSummary {
            checked: 100,
            ..Default::default()
        };
        let result = summarize_download(
            &[
                report("E01.mkv", Verdict::Ok),
                report("E02.mkv", Verdict::Damaged),
            ],
            Some(pieces),
            0,
        );
        let text = result.summary.unwrap();
        assert!(text.starts_with("1 of 2 files damaged: E02.mkv"), "{text}");
        assert!(text.contains("published file"), "{text}");
        let ok = summarize_download(&[report("E01.mkv", Verdict::Ok)], None, 1);
        assert_eq!(
            ok.summary.unwrap(),
            "1 file with no problems · repaired (1 time)"
        );
    }

    #[test]
    fn subtitles_borrow_the_duration_of_their_video() {
        let durations = vec![
            ("ep01".to_string(), 1300.0),
            ("ep01 extra".to_string(), 90.0),
        ];
        assert_eq!(
            duration_for_subtitle(Path::new("C:/s/Ep01.es.srt"), &durations),
            Some(1300.0)
        );
        assert_eq!(
            duration_for_subtitle(Path::new("C:/s/Ep02.srt"), &durations),
            None
        );
    }
}
