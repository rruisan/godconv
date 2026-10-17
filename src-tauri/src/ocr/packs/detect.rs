use std::path::Path;

use tauri::AppHandle;

use crate::ocr;
use crate::probe::{ext_of, is_video_path, probe_tracks};

/// Idioma (BCP-47) del subtítulo de imagen que se convertiría de este archivo.
pub async fn bitmap_sub_language(app: &AppHandle, path: &str) -> Option<String> {
    let p = Path::new(path);
    if is_video_path(p) || matches!(ext_of(p).as_str(), "mks" | "mka") {
        if let Ok(probed) = probe_tracks(app, path).await {
            let first = probed.tracks.iter().find(|t| t.kind == "subtitle")?;
            return first
                .language
                .as_deref()
                .and_then(ocr::bcp47_for_iso)
                .map(Into::into);
        }
    }
    ocr::language_from_hint(path)
        .and_then(ocr::bcp47_for_iso)
        .map(Into::into)
}
