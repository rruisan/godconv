//! Subtítulos de YouTube aparte de `--write-subs`.
//!
//! `es.*` hace que yt-dlp pida `es` y `es-orig`. En los dos la URL que elige lleva
//! `variant=gemini` (o `tlang`, una traducción automática). YouTube responde 429 a esas
//! peticiones y no llega ningún archivo. Aquí se elige la pista del idioma, se quita
//! `variant=gemini` y se baja una sola vez, con la impersonación que yt-dlp ya trae.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use serde_json::Value;
use tauri::AppHandle;

use crate::downloads::media::hub::MediaHandle;
use crate::downloads::model::MediaDownloadOptions;
use crate::formats::subtitles::{parse_text, write_format};
use crate::infra::ffmpeg::run_ffmpeg_watch;
use crate::infra::sidecar::run_capture;
use crate::probe::{is_audio_path, is_video_path};

pub(super) fn is_youtube_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    let rest = lower
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.split('@').next_back().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host);
    host == "youtu.be"
        || host.ends_with(".youtu.be")
        || host == "youtube.com"
        || host.ends_with(".youtube.com")
        || host == "youtube-nocookie.com"
        || host.ends_with(".youtube-nocookie.com")
}

/// Baja los subtítulos pedidos cuando el enlace es de YouTube. `Ok(Some(aviso))` si no
/// se pudo guardar ninguno; un fallo aquí no invalida el audio o el vídeo ya bajado.
pub(super) async fn download_youtube_captions(
    app: &AppHandle,
    handle: &MediaHandle,
) -> Result<Option<String>, String> {
    let (url, options, output_dir, files) = {
        let snap = handle.state.lock().await;
        if !is_youtube_url(&snap.url) {
            return Ok(None);
        }
        let mode = snap.options.subtitles.trim().to_ascii_lowercase();
        if mode.is_empty() || mode == "none" {
            return Ok(None);
        }
        (
            snap.url.clone(),
            snap.options.clone(),
            snap.output_dir.clone(),
            snap.files.clone(),
        )
    };

    {
        let mut snap = handle.state.lock().await;
        snap.stage = Some(tr!("Descargando subtítulos", "Downloading subtitles"));
    }

    let targets = media_targets(&output_dir, &files, &options);
    if targets.is_empty() {
        return Ok(None);
    }

    let playlist = options.playlist;
    let (stdout, stderr, code) = run_capture(
        app,
        "yt-dlp",
        vec![
            "--ignore-config".into(),
            "--no-warnings".into(),
            "--no-colors".into(),
            "--skip-download".into(),
            "--ignore-no-formats-error".into(),
            if playlist {
                "--yes-playlist".into()
            } else {
                "--no-playlist".into()
            },
            "-J".into(),
            "--".into(),
            url,
        ],
    )
    .await?;
    if handle.cancelled.load(Ordering::SeqCst) {
        return Err("Cancelado".into());
    }
    if code != 0 {
        tracing::warn!(
            target: "process",
            tool = "yt-dlp",
            "no se pudo leer la lista de subtítulos de YouTube"
        );
        let _ = stderr;
        return Ok(Some(unreadable_captions()));
    }

    let info: Value = match serde_json::from_slice(&stdout).or_else(|_| {
        let text = String::from_utf8_lossy(&stdout);
        let start = text.find('{').unwrap_or(0);
        serde_json::from_str(&text[start..])
    }) {
        Ok(value) => value,
        Err(err) => {
            tracing::warn!(error = %err, "la ficha de YouTube no trae subtítulos legibles");
            return Ok(Some(unreadable_captions()));
        }
    };

    let videos = info_videos(&info);
    let single = videos.len() == 1;
    let mut saved = 0usize;
    let mut failed = false;
    let mut attempted = false;
    for video in videos {
        if handle.cancelled.load(Ordering::SeqCst) {
            return Err("Cancelado".into());
        }
        let id = video.get("id").and_then(Value::as_str).unwrap_or("");
        let picks = select_caption_urls(video, &options.sub_langs, options.auto_subs);
        if picks.is_empty() {
            continue;
        }
        attempted = true;
        let matched: Vec<&PathBuf> = targets
            .iter()
            .filter(|path| {
                id.is_empty() || file_matches_id(path, id) || (single && targets.len() == 1)
            })
            .collect();
        for media in matched {
            let Save { ok, failed: bad } = save_picks(app, handle, media, &options, &picks).await?;
            saved += ok;
            failed |= bad;
        }
    }

    if saved == 0 {
        return Ok(Some(if attempted {
            tr!(
                "YouTube no dejó bajar los subtítulos de ese vídeo.",
                "YouTube didn't allow downloading the subtitles for that video."
            )
        } else {
            tr!(
                "Ese vídeo no tiene subtítulos en los idiomas elegidos.",
                "That video has no subtitles in the chosen languages."
            )
        }));
    }
    if failed {
        return Ok(Some(tr!(
            "Algunos subtítulos no se pudieron bajar de YouTube.",
            "Some subtitles couldn't be downloaded from YouTube."
        )));
    }
    Ok(None)
}

fn unreadable_captions() -> String {
    tr!(
        "No se pudieron leer los subtítulos de YouTube.",
        "Couldn't read the YouTube subtitles."
    )
}

struct Save {
    ok: usize,
    failed: bool,
}

async fn save_picks(
    app: &AppHandle,
    handle: &MediaHandle,
    media: &Path,
    options: &MediaDownloadOptions,
    picks: &[(String, String)],
) -> Result<Save, String> {
    let audio = is_audio_path(media) || options.kind.eq_ignore_ascii_case("audio");
    let mut mode = options.subtitles.trim().to_ascii_lowercase();
    if audio && mode == "embed" {
        mode = "srt".into();
    }
    let mut saved = Vec::new();
    let mut failed = false;
    for (lang, url) in picks {
        if handle.cancelled.load(Ordering::SeqCst) {
            return Err("Cancelado".into());
        }
        match download_caption(app, url).await {
            Ok(body) => {
                let ext = caption_ext(url);
                match write_caption(media, lang, &mode, &ext, &body) {
                    Ok(path) => saved.push((lang.clone(), path)),
                    Err(err) => {
                        tracing::warn!(lang = %lang, error = %err, "no se pudo guardar el subtítulo");
                        failed = true;
                    }
                }
            }
            Err(err) => {
                tracing::warn!(lang = %lang, error = %err, "YouTube no entregó el subtítulo");
                failed = true;
                if err.contains("429") {
                    break;
                }
            }
        }
    }

    let ok = saved.len();
    if mode == "embed" && is_video_path(media) && !saved.is_empty() {
        let subs: Vec<(String, String)> = saved
            .iter()
            .filter_map(|(lang, path)| {
                let text = std::fs::read_to_string(path).ok()?;
                Some((lang.clone(), text))
            })
            .collect();
        if embed_into_video(app, handle, media, &subs).await.is_ok() {
            for (_, path) in &saved {
                let _ = std::fs::remove_file(path);
            }
        }
    }
    Ok(Save { ok, failed })
}

fn media_targets(
    output_dir: &str,
    files: &[crate::downloads::model::DownloadFile],
    options: &MediaDownloadOptions,
) -> Vec<PathBuf> {
    let audio = options.kind.eq_ignore_ascii_case("audio");
    let mut out = Vec::new();
    for file in files {
        let path = if Path::new(&file.name).is_absolute() {
            PathBuf::from(&file.name)
        } else {
            PathBuf::from(output_dir).join(&file.name)
        };
        if !path.is_file() {
            continue;
        }
        let wanted = if audio {
            is_audio_path(&path)
        } else {
            is_video_path(&path)
        };
        if wanted {
            out.push(path);
        }
    }
    out
}

fn file_matches_id(path: &Path, id: &str) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.contains(&format!("[{id}]")))
}

fn info_videos(info: &Value) -> Vec<&Value> {
    match info.get("entries").and_then(Value::as_array) {
        Some(entries) if !entries.is_empty() => entries.iter().collect(),
        _ => vec![info],
    }
}

/// Una URL por idioma pedido. No incluye traducciones automáticas (`tlang`): YouTube las
/// corta con 429. Si la única pista del idioma es la de Gemini, se le quita `variant`.
pub(super) fn select_caption_urls(
    info: &Value,
    sub_langs: &str,
    auto_subs: bool,
) -> Vec<(String, String)> {
    let mut best: BTreeMap<String, (i32, String)> = BTreeMap::new();
    let codes = requested_codes(sub_langs);

    let consider = |best: &mut BTreeMap<String, (i32, String)>, lang: &str, tracks: &Value| {
        let Some((score, url)) = best_track(tracks) else {
            return;
        };
        if score <= -500 {
            return;
        }
        let lang = lang_base(lang).to_ascii_lowercase();
        match best.get(&lang) {
            Some((prev, _)) if *prev >= score => {}
            _ => {
                best.insert(lang, (score, url));
            }
        }
    };

    if let Some(manual) = info.get("subtitles").and_then(Value::as_object) {
        for (key, tracks) in manual {
            if key == "live_chat" {
                continue;
            }
            if codes_include(&codes, key) {
                consider(&mut best, key, tracks);
            }
        }
    }
    if auto_subs {
        if let Some(auto) = info.get("automatic_captions").and_then(Value::as_object) {
            for (key, tracks) in auto {
                if !key.ends_with("-orig") {
                    continue;
                }
                if codes_include(&codes, key) {
                    consider(&mut best, key, tracks);
                }
            }
        }
    }

    best.into_iter()
        .map(|(lang, (_, url))| (lang, url))
        .collect()
}

enum Codes {
    All,
    List(Vec<String>),
}

fn requested_codes(raw: &str) -> Codes {
    let parts: Vec<String> = raw
        .split(',')
        .map(|part| {
            part.trim()
                .trim_end_matches(".*")
                .trim_matches('*')
                .to_ascii_lowercase()
        })
        .filter(|part| !part.is_empty())
        .collect();
    if parts.iter().any(|part| part == "all") {
        Codes::All
    } else if parts.is_empty() {
        Codes::List(vec!["es".into(), "en".into()])
    } else {
        Codes::List(parts)
    }
}

fn codes_include(codes: &Codes, key: &str) -> bool {
    match codes {
        Codes::All => true,
        Codes::List(list) => list.iter().any(|code| key_matches(key, code)),
    }
}

fn key_matches(key: &str, code: &str) -> bool {
    let base = lang_base(key);
    base.eq_ignore_ascii_case(code) || base.to_ascii_lowercase().starts_with(&format!("{code}-"))
}

fn lang_base(key: &str) -> &str {
    key.strip_suffix("-orig").unwrap_or(key)
}

fn best_track(tracks: &Value) -> Option<(i32, String)> {
    let list = tracks.as_array()?;
    let mut best: Option<(i32, String)> = None;
    for track in list {
        let ext = track.get("ext").and_then(Value::as_str).unwrap_or("");
        let url = track.get("url").and_then(Value::as_str).unwrap_or("");
        if url.is_empty() {
            continue;
        }
        let score = track_score(url, ext);
        if best.as_ref().is_none_or(|(prev, _)| score > *prev) {
            let url = if query_value(url, "variant").as_deref() == Some("gemini") {
                without_query_param(url, "variant")
            } else {
                url.to_string()
            };
            best = Some((score, url));
        }
    }
    best
}

fn track_score(url: &str, ext: &str) -> i32 {
    let variant = query_value(url, "variant").unwrap_or_default();
    let translated = query_value(url, "tlang").is_some_and(|value| !value.is_empty());
    let mut score = match ext {
        "vtt" => 8,
        "srt" => 7,
        "ttml" => 3,
        _ => 0,
    };
    if translated {
        score -= 1000;
    }
    if variant == "gemini" {
        score -= 100;
    } else if variant.is_empty() || variant == "timing-optimized" {
        score += 50;
    }
    score
}

fn query_value(url: &str, key: &str) -> Option<String> {
    let query = url.split_once('?')?.1.split('#').next()?;
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name == key {
            return Some(value.to_string());
        }
    }
    None
}

fn without_query_param(url: &str, key: &str) -> String {
    let Some((base, rest)) = url.split_once('?') else {
        return url.to_string();
    };
    let (query, fragment) = match rest.split_once('#') {
        Some((query, fragment)) => (query, Some(fragment)),
        None => (rest, None),
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| pair.split_once('=').map(|(name, _)| name).unwrap_or(pair) != key)
        .collect();
    let mut out = if kept.is_empty() {
        base.to_string()
    } else {
        format!("{base}?{}", kept.join("&"))
    };
    if let Some(fragment) = fragment {
        out.push('#');
        out.push_str(fragment);
    }
    out
}

fn caption_ext(url: &str) -> String {
    query_value(url, "fmt").unwrap_or_else(|| "vtt".into())
}

async fn download_caption(app: &AppHandle, url: &str) -> Result<String, String> {
    let dir = std::env::temp_dir().join(format!("godconv-cap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join("caption.vtt");
    let _ = std::fs::remove_file(&dest);
    let (stdout, stderr, code) = run_capture(
        app,
        "yt-dlp",
        vec![
            "--ignore-config".into(),
            "--no-warnings".into(),
            "--no-colors".into(),
            "--impersonate".into(),
            "chrome".into(),
            "--use-extractors".into(),
            "generic".into(),
            "--retries".into(),
            "0".into(),
            "--no-playlist".into(),
            "--output".into(),
            dest.to_string_lossy().into_owned(),
            "--".into(),
            url.to_string(),
        ],
    )
    .await?;
    if let Some(bytes) = read_downloaded(&dir, &dest) {
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if text.contains("Too Many Requests") || text.contains("automated queries") {
            return Err("HTTP 429".into());
        }
        if !text.trim_start().starts_with('<') && looks_like_captions(&text) {
            return Ok(text);
        }
    }
    let err = String::from_utf8_lossy(&stderr);
    let out = String::from_utf8_lossy(&stdout);
    let blob = format!("{err}\n{out}");
    if code != 0 && blob.contains("429") {
        return Err("HTTP 429".into());
    }
    Err("no se pudo descargar la pista".into())
}

fn read_downloaded(dir: &Path, dest: &Path) -> Option<Vec<u8>> {
    if dest.is_file() {
        let bytes = std::fs::read(dest).ok()?;
        let _ = std::fs::remove_file(dest);
        return Some(bytes);
    }
    let path = std::fs::read_dir(dir).ok()?.flatten().find_map(|entry| {
        let path = entry.path();
        path.is_file().then_some(path)
    })?;
    let bytes = std::fs::read(&path).ok()?;
    let _ = std::fs::remove_file(path);
    Some(bytes)
}

fn looks_like_captions(text: &str) -> bool {
    let head = text.trim_start();
    head.starts_with("WEBVTT")
        || head.starts_with("1\n")
        || head.starts_with("1\r\n")
        || head.contains("-->")
}

fn write_caption(
    media: &Path,
    lang: &str,
    mode: &str,
    source_ext: &str,
    body: &str,
) -> Result<PathBuf, String> {
    let format = match mode {
        "vtt" | "ass" | "lrc" => mode,
        "original" => {
            if source_ext == "srt" {
                "srt"
            } else {
                "vtt"
            }
        }
        _ => "srt",
    };
    let cues = parse_text(body, if source_ext == "srt" { "srt" } else { "vtt" })?;
    if cues.is_empty() {
        return Err("la pista llegó vacía".into());
    }
    let bytes = write_format(&cues, format)?;
    let stem = media
        .file_stem()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "subs".into());
    let dir = media.parent().unwrap_or(Path::new("."));
    let target = dir.join(format!("{stem}.{lang}.{format}"));
    let partial = dir.join(format!("{stem}.{lang}.{format}.part"));
    std::fs::write(&partial, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&partial, &target).map_err(|e| {
        let _ = std::fs::remove_file(&partial);
        e.to_string()
    })?;
    Ok(target)
}

async fn embed_into_video(
    app: &AppHandle,
    handle: &MediaHandle,
    video: &Path,
    subs: &[(String, String)],
) -> Result<(), String> {
    let dir = video.parent().unwrap_or(Path::new("."));
    let stem = video
        .file_stem()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = video
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let codec = match ext.as_str() {
        "mkv" => "srt",
        "webm" => "webvtt",
        _ => "mov_text",
    };
    let out_path = dir.join(format!("{stem}.godconv.{ext}"));
    let mut temps = Vec::new();
    let mut args = vec![
        "-y".into(),
        "-i".into(),
        video.to_string_lossy().into_owned(),
    ];
    for (index, (_, text)) in subs.iter().enumerate() {
        let path = dir.join(format!("{stem}.godconv{index}.srt"));
        std::fs::write(&path, text).map_err(|e| e.to_string())?;
        args.push("-i".into());
        args.push(path.to_string_lossy().into_owned());
        temps.push(path);
    }
    args.extend(["-map".into(), "0".into()]);
    for index in 0..subs.len() {
        args.extend(["-map".into(), (index + 1).to_string()]);
    }
    args.extend(["-c".into(), "copy".into(), "-c:s".into(), codec.into()]);
    args.push(out_path.to_string_lossy().into_owned());
    let result = run_ffmpeg_watch(app, args, &handle.cancelled, |_| {}).await;
    for path in &temps {
        let _ = std::fs::remove_file(path);
    }
    if let Err(err) = result {
        let _ = std::fs::remove_file(&out_path);
        return Err(err);
    }
    std::fs::rename(&out_path, video).map_err(|e| {
        let _ = std::fs::remove_file(&out_path);
        e.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::{select_caption_urls, track_score, without_query_param};
    use serde_json::json;

    #[test]
    fn drops_gemini_variant_and_keeps_the_signature() {
        let url =
            "https://www.youtube.com/api/timedtext?v=abc&lang=es&variant=gemini&fmt=vtt&sig=1";
        let cleaned = without_query_param(url, "variant");
        assert_eq!(
            cleaned,
            "https://www.youtube.com/api/timedtext?v=abc&lang=es&fmt=vtt&sig=1"
        );
        assert!(!cleaned.contains("gemini"));
    }

    #[test]
    fn prefers_original_track_over_translation_and_strips_gemini() {
        let info = json!({
            "id": "abc",
            "subtitles": {},
            "automatic_captions": {
                "es": [
                    {"ext": "vtt", "url": "https://example.test/t?lang=en&tlang=es&fmt=vtt"},
                    {"ext": "vtt", "url": "https://example.test/g?lang=es&variant=gemini&fmt=vtt"}
                ],
                "es-orig": [
                    {"ext": "vtt", "url": "https://example.test/o?lang=es&variant=gemini&fmt=vtt&sig=9"}
                ],
                "en-orig": [
                    {"ext": "vtt", "url": "https://example.test/en?lang=en&variant=timing-optimized&fmt=vtt"}
                ],
                "fr": [
                    {"ext": "vtt", "url": "https://example.test/fr?lang=es&variant=gemini&tlang=fr&fmt=vtt"}
                ]
            }
        });
        let picks = select_caption_urls(&info, "es.*", true);
        assert_eq!(picks.len(), 1);
        assert_eq!(picks[0].0, "es");
        assert!(picks[0].1.contains("sig=9"));
        assert!(!picks[0].1.contains("gemini"));
        assert!(!picks[0].1.contains("tlang"));
        assert!(
            track_score(
                "https://example.test/en?variant=timing-optimized&fmt=vtt",
                "vtt"
            ) > 0
        );
        assert!(track_score("https://example.test/t?tlang=es&fmt=vtt", "vtt") < -500);
    }

    #[test]
    fn all_keeps_original_auto_tracks_only() {
        let info = json!({
            "subtitles": {"es": [{"ext": "vtt", "url": "https://example.test/manual?lang=es&fmt=vtt"}]},
            "automatic_captions": {
                "en-orig": [{"ext": "vtt", "url": "https://example.test/en?lang=en&fmt=vtt"}],
                "fr": [{"ext": "vtt", "url": "https://example.test/fr?tlang=fr&fmt=vtt"}]
            }
        });
        let picks = select_caption_urls(&info, "all", true);
        let langs: Vec<&str> = picks.iter().map(|(lang, _)| lang.as_str()).collect();
        assert_eq!(langs, vec!["en", "es"]);
    }
}
