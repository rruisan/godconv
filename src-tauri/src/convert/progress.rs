//! Eventos `job-progress` hacia la interfaz.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Emitter};

use crate::convert::model::JobProgress;
use crate::ocr::BASE_PERCENT;

pub(super) fn emit_job_progress(
    app: &AppHandle,
    id: &str,
    percent: f32,
    encoded_ms: i64,
    elapsed_secs: u64,
    stage: Option<&str>,
) {
    let _ = app.emit(
        "job-progress",
        JobProgress {
            id: id.to_string(),
            percent,
            eta_secs: None,
            encoded_ms,
            elapsed_secs,
            stage: stage.map(|s| s.to_string()),
        },
    );
}

pub(super) fn emit_progress(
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

/// Estado de emisión por job: con dos conversiones a la vez, unos estáticos
/// globales se pisarían el throttle y el porcentaje entre sí.
pub struct JobEmitter {
    app: AppHandle,
    job_id: String,
    duration_ms: Option<i64>,
    started: Instant,
    last_emit_ms: AtomicU64,
    last_pct_x10: AtomicU32,
}

impl JobEmitter {
    pub fn new(app: &AppHandle, job_id: &str, duration_ms: Option<i64>) -> Self {
        Self {
            app: app.clone(),
            job_id: job_id.to_string(),
            duration_ms,
            started: Instant::now(),
            last_emit_ms: AtomicU64::new(0),
            last_pct_x10: AtomicU32::new(0),
        }
    }

    pub fn emit(&self, percent: f32, encoded_ms: i64, stage: &str, force: bool) {
        let pct_x10 = (percent.clamp(1.0, 99.5) * 10.0) as u32;
        let last_pct = self.last_pct_x10.load(Ordering::Relaxed);
        let jumped = pct_x10 >= last_pct.saturating_add(4);
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        if !force
            && now_ms.saturating_sub(self.last_emit_ms.load(Ordering::Relaxed)) < 120
            && !jumped
        {
            return;
        }
        self.last_emit_ms.store(now_ms, Ordering::Relaxed);
        let percent = self
            .last_pct_x10
            .fetch_max(pct_x10, Ordering::Relaxed)
            .max(pct_x10) as f32
            / 10.0;

        // El OCR arranca en BASE_PERCENT, no en cero: extrapolar sobre el
        // porcentaje absoluto daría un ETA corto que solo sabe crecer.
        let elapsed = self.started.elapsed().as_secs_f32().max(0.4);
        let phase = ((percent - BASE_PERCENT) / (99.5 - BASE_PERCENT)).clamp(0.0, 1.0);
        let eta = if phase >= 0.02 {
            Some((elapsed * (1.0 - phase) / phase).max(0.0) as u64)
        } else {
            None
        };
        let _ = self.app.emit(
            "job-progress",
            JobProgress {
                id: self.job_id.clone(),
                percent,
                eta_secs: eta,
                encoded_ms: match self.duration_ms {
                    Some(d) if d > 0 => encoded_ms.clamp(0, d),
                    _ => encoded_ms.max(0),
                },
                elapsed_secs: self.started.elapsed().as_secs(),
                stage: Some(stage.to_string()),
            },
        );
    }
}
