use std::path::PathBuf;

use tauri::AppHandle;

use crate::ocr;
use crate::probe::{is_video_path, probe_tracks};
use crate::tracks::codecs::is_pgs;

/// Idiomas (BCP-47, `None` = sin idioma) de los subtítulos PGS de esos vídeos.
pub async fn pgs_languages(app: &AppHandle, videos: &[PathBuf]) -> Vec<Option<String>> {
    let mut out = Vec::new();
    for video in videos.iter().filter(|v| v.is_file() && is_video_path(v)) {
        let Ok(probed) = probe_tracks(app, &video.to_string_lossy()).await else {
            continue;
        };
        for track in probed.tracks {
            if track.kind == "subtitle" && is_pgs(&track.codec) {
                let lang = track
                    .language
                    .as_deref()
                    .and_then(ocr::bcp47_for_iso)
                    .map(String::from);
                if !out.contains(&lang) {
                    out.push(lang);
                }
            }
        }
    }
    out
}
