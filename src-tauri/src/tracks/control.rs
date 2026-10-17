use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Estado compartido entre un trabajo de extracción y la cola de descargas.
#[derive(Debug, Clone)]
pub struct ExtractControl {
    stage: Arc<Mutex<Option<String>>>,
    pub(super) cancelled: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
    /// Vídeo en curso (1-based) y total de la tanda.
    videos: Arc<(AtomicU32, AtomicU32)>,
    /// Avance (0-100) del paso en curso; -1 si el paso no lo da.
    step_percent: Arc<AtomicI32>,
}

impl Default for ExtractControl {
    fn default() -> Self {
        Self {
            stage: Arc::default(),
            cancelled: Arc::default(),
            active: Arc::default(),
            videos: Arc::default(),
            step_percent: Arc::new(AtomicI32::new(-1)),
        }
    }
}

pub struct ActiveGuard(Arc<AtomicBool>);

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl ExtractControl {
    pub fn stage(&self) -> Option<String> {
        self.stage.lock().ok().and_then(|stage| stage.clone())
    }

    pub fn set_stage(&self, stage: impl Into<String>) {
        self.step_percent.store(-1, Ordering::Relaxed);
        if let Ok(mut slot) = self.stage.lock() {
            *slot = Some(stage.into());
        }
    }

    /// Etapa con su avance: el texto lleva el porcentaje y además queda como número.
    pub fn set_stage_percent(&self, what: &str, percent: u32) {
        let percent = percent.min(100);
        if let Ok(mut slot) = self.stage.lock() {
            *slot = Some(format!("{what} · {percent}%"));
        }
        self.step_percent.store(percent as i32, Ordering::Relaxed);
    }

    /// Avance del paso en curso, si se conoce.
    pub fn step_percent(&self) -> Option<u32> {
        u32::try_from(self.step_percent.load(Ordering::Relaxed)).ok()
    }

    pub fn set_videos(&self, current: u32, total: u32) {
        self.videos.0.store(current, Ordering::Relaxed);
        self.videos.1.store(total, Ordering::Relaxed);
    }

    /// `(vídeo en curso, total)`; `None` si aún no se sabe.
    pub fn videos(&self) -> Option<(u32, u32)> {
        let total = self.videos.1.load(Ordering::Relaxed);
        (total > 0).then(|| (self.videos.0.load(Ordering::Relaxed), total))
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.cancelled, &other.cancelled)
    }

    /// `true` solo mientras el trabajo ya tiene hueco y está trabajando de verdad.
    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }

    pub fn begin(&self) -> ActiveGuard {
        self.active.store(true, Ordering::SeqCst);
        ActiveGuard(self.active.clone())
    }

    /// Espera a que ffmpeg/OCR suelten el vídeo (en Windows, borrar un archivo
    /// abierto falla).
    pub async fn wait_idle(&self, timeout: Duration) {
        let deadline = tokio::time::Instant::now() + timeout;
        while self.active.load(Ordering::SeqCst) && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}
