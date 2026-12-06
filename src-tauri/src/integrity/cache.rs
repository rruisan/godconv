//! Informes ya hechos, por archivo: si no ha cambiado (mismo tamaño y fecha) y se miró
//! al menos igual de a fondo, no se vuelve a decodificar. Se guarda en disco para que
//! una biblioteca grande no se revise entera en cada arranque. Los textos del informe
//! van en el idioma de cuando se hizo: si se cambia de idioma, se vuelve a comprobar.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::integrity::model::{Depth, IntegrityReport};

const FILE_NAME: &str = "integrity-cache.json";
const MAX_ENTRIES: usize = 4000;

#[derive(Serialize, Deserialize)]
struct Entry {
    size: u64,
    modified_ns: u128,
    report: IntegrityReport,
    /// Idioma de los textos del informe (los de antes de haber idiomas, en español).
    #[serde(default = "spanish")]
    language: String,
}

fn spanish() -> String {
    "es".into()
}

struct Cache {
    path: PathBuf,
    entries: HashMap<String, Entry>,
}

static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();

/// Carga la caché de `dir` (la carpeta de datos de la app). Sin llamarla, no hay caché.
pub fn init(dir: &Path) {
    let path = dir.join(FILE_NAME);
    let entries = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    let _ = CACHE.set(Mutex::new(Cache { path, entries }));
}

fn key(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").to_lowercase()
}

/// Huella del archivo en disco: tamaño y fecha de modificación.
pub(crate) fn fingerprint(path: &Path) -> Option<(u64, u128)> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((meta.len(), modified))
}

pub(crate) fn lookup(path: &Path, depth: Depth) -> Option<IntegrityReport> {
    let (size, modified_ns) = fingerprint(path)?;
    let cache = CACHE.get()?.lock().ok()?;
    let entry = cache.entries.get(&key(path))?;
    (entry.size == size
        && entry.modified_ns == modified_ns
        && entry.report.depth >= depth
        && entry.language == crate::i18n::current().code())
    .then(|| entry.report.clone())
}

pub(crate) fn store(path: &Path, report: &IntegrityReport) {
    let Some((size, modified_ns)) = fingerprint(path) else {
        return;
    };
    let Some(cache) = CACHE.get() else {
        return;
    };
    let Ok(mut cache) = cache.lock() else {
        return;
    };
    cache.entries.insert(
        key(path),
        Entry {
            size,
            modified_ns,
            report: report.clone(),
            language: crate::i18n::current().code().into(),
        },
    );
    if cache.entries.len() > MAX_ENTRIES {
        // Fuera los más antiguos.
        let mut by_age: Vec<(String, u64)> = cache
            .entries
            .iter()
            .map(|(k, e)| (k.clone(), e.report.checked_at))
            .collect();
        by_age.sort_by_key(|(_, at)| *at);
        let excess = cache.entries.len() - MAX_ENTRIES;
        for (k, _) in by_age.into_iter().take(excess) {
            cache.entries.remove(&k);
        }
    }
    if let Ok(json) = serde_json::to_string(&cache.entries) {
        let tmp = cache.path.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &cache.path);
        }
    }
}

/// Olvida lo que se sabía de un archivo (p. ej. al repararlo).
pub(crate) fn forget(path: &Path) {
    if let Some(cache) = CACHE.get() {
        if let Ok(mut cache) = cache.lock() {
            cache.entries.remove(&key(path));
        }
    }
}
