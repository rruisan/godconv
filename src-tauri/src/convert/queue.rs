use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use tauri_plugin_shell::process::CommandChild;

pub struct JobControl {
    pub cancelled: Arc<AtomicBool>,
    pub child: Arc<Mutex<Option<CommandChild>>>,
}

/// Conversiones vivas y el semáforo que limita cuántas corren a la vez.
pub struct ConvertQueue {
    pub(super) controls: Mutex<HashMap<String, JobControl>>,
    pub(super) gate: Arc<tokio::sync::Semaphore>,
}

impl ConvertQueue {
    pub fn new() -> Self {
        Self {
            controls: Mutex::new(HashMap::new()),
            gate: Arc::new(tokio::sync::Semaphore::new(2)),
        }
    }
}
