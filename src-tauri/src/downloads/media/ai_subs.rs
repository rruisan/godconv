//! Subtítulos por Whisper local, según `subSource`: `fallback` pide antes los de la web en una
//! pasada aparte y genera los que falten; `local` los genera todos sin pedirlos a la web.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Instant;

use tauri::AppHandle;

use crate::downloads::media::hub::MediaHandle;
use crate::downloads::media::ytdlp::runner::download_subtitles_only;
use crate::formats::subtitles::write_format;
use crate::infra::ffmpeg::run_ffmpeg_watch;
use crate::probe::{is_audio_path, is_video_path, probe_tracks};
use crate::transcribe::{self, Marks, Phase, Request, Speakers, Transcript};

const SIDECAR_EXTS: [&str; 5] = ["srt", "vtt", "ass", "ssa", "lrc"];
/// Tope de hablantes que se acepta pedir; con más, mejor que el agrupamiento decida.
const MAX_SPEAKERS: u32 = 20;

/// Genera los subtítulos que falten. `Ok(Some(aviso))` si algo no pudo hacerse (la descarga
/// sigue siendo válida); `Err` solo si se cancela.
pub(super) async fn generate_missing(
    app: &AppHandle,
    handle: &MediaHandle,
) -> Result<Option<String>, String> {
    let (dir, files, options) = {
        let snap = handle.state.lock().await;
        (
            PathBuf::from(&snap.output_dir),
            snap.files.clone(),
            snap.options.clone(),
        )
    };
    let audio = options.kind.eq_ignore_ascii_case("audio");
    // Incrustar solo cabe en un vídeo. En audio el equivalente es un .srt al lado.
    let mut mode = options.subtitles.trim().to_ascii_lowercase();
    if audio && mode == "embed" {
        mode = "srt".into();
    }
    if options.sub_source == "download" || mode.is_empty() || mode == "none" {
        return Ok(None);
    }
    let embed = mode == "embed";

    let mut videos: Vec<PathBuf> = Vec::new();
    for file in &files {
        let path = if Path::new(&file.name).is_absolute() {
            PathBuf::from(&file.name)
        } else {
            dir.join(&file.name)
        };
        let wanted = if audio {
            is_audio_path(&path)
        } else {
            is_video_path(&path)
        };
        if path.is_file() && wanted && !videos.contains(&path) {
            videos.push(path);
        }
    }

    // Al reanudar, lo que ya tiene subtítulos no se toca: ni se piden de nuevo a la web ni se
    // vuelven a generar o incrustar.
    let mut pending: Vec<PathBuf> = Vec::new();
    for video in videos {
        if !has_subtitles(app, &video, embed).await {
            pending.push(video);
        }
    }
    if pending.is_empty() {
        return Ok(None);
    }

    if options.sub_source == "fallback" {
        set_stage(
            handle,
            tr_str!("Descargando subtítulos", "Downloading subtitles"),
            None,
        )
        .await;
        // Un fallo (p. ej. 429) no importa: lo que falte se genera en local.
        let _ = download_subtitles_only(app, handle).await;
        if handle.cancelled.load(Ordering::SeqCst) {
            return Err("Cancelado".into());
        }
    }

    let mut problems: Vec<String> = Vec::new();
    if embed && options.sub_source == "fallback" {
        for video in &pending {
            if let Err(err) = embed_downloaded(app, handle, video).await {
                problems.push(err);
            }
        }
    }

    let mut todo: Vec<PathBuf> = Vec::new();
    for video in &pending {
        if !has_subtitles(app, video, embed).await {
            todo.push(video.clone());
        }
    }
    if todo.is_empty() {
        return Ok(problems
            .first()
            .map(|p| tr!("Subtítulos: {p}", "Subtitles: {p}")));
    }

    set_stage(
        handle,
        tr_str!("Preparando el motor de voz", "Preparing the speech engine"),
        None,
    )
    .await;
    let installed = transcribe::ensure_installed(app, &handle.cancelled, |stage, fraction| {
        set_stage_now(handle, stage, Some(fraction * 100.0), None);
    })
    .await;
    if let Err(err) = installed {
        return fail_or_cancel(
            handle,
            tr!(
                "Subtítulos por IA no disponibles: {err}",
                "AI subtitles not available: {err}"
            ),
        );
    }

    // Sin el separador los subtítulos siguen saliendo, solo que sin marcar las voces.
    let mut notes: Vec<String> = Vec::new();
    let mut speakers = speaker_request(&options.speaker_marks, &options.speaker_count);
    if speakers.is_some() {
        set_stage(
            handle,
            tr_str!(
                "Preparando el separador de hablantes",
                "Preparing the speaker separator"
            ),
            None,
        )
        .await;
        let installed =
            transcribe::ensure_speakers_installed(app, &handle.cancelled, |stage, fraction| {
                set_stage_now(handle, stage, Some(fraction * 100.0), None);
            })
            .await;
        if let Err(err) = installed {
            if handle.cancelled.load(Ordering::SeqCst) {
                return Err("Cancelado".into());
            }
            notes.push(tr!(
                "separador no disponible: {err}",
                "separator not available: {err}"
            ));
            speakers = None;
        }
    }

    let language = request_language(&options.sub_langs);
    let request = Request {
        language: &language,
        quality: &options.transcribe_quality,
        speakers,
    };
    let total = todo.len();
    let started = Instant::now();
    for (index, path) in todo.iter().enumerate() {
        let name = path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let counter = format!("{}/{}", index + 1, total);
        let label = tr!("Transcribiendo {counter}", "Transcribing {counter}");
        set_stage(handle, &label, Some(index as f32 / total as f32 * 100.0)).await;

        let outcome = transcribe::transcribe(
            app,
            path,
            &request,
            &handle.cancelled,
            &handle.child,
            |phase, fraction| {
                let overall = (index as f32 + fraction) / total as f32;
                let stage = match phase {
                    Phase::Speech => label.clone(),
                    Phase::Speakers => {
                        tr!(
                            "Separando hablantes {counter}",
                            "Separating speakers {counter}"
                        )
                    }
                };
                set_stage_now(
                    handle,
                    &stage,
                    Some(overall * 100.0),
                    eta_secs(started, overall),
                );
            },
        )
        .await;
        let problem = match outcome {
            Err(_) if handle.cancelled.load(Ordering::SeqCst) => return Err("Cancelado".into()),
            Err(err) => Some(err),
            Ok(None) => Some(tr!("no se oye voz", "no speech heard")),
            Ok(Some(transcript)) => {
                if let Some(note) = &transcript.note {
                    notes.push(format!("{name}: {note}"));
                }
                write_result(app, handle, path, &transcript, &mode)
                    .await
                    .err()
            }
        };
        if let Some(err) = problem {
            tracing::warn!(file = %path.display(), error = %err, "subtítulos por IA sin generar");
            problems.push(format!("{name}: {err}"));
        }
    }

    {
        let mut snap = handle.state.lock().await;
        snap.stage = None;
    }
    Ok(summary(&problems, &notes, total))
}

/// El aviso final: lo que no se generó y, aparte, dónde no se separaron las voces.
fn summary(problems: &[String], notes: &[String], total: usize) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(first) = problems.first() {
        parts.push(tr!(
            "Subtítulos por IA: {} de {total} sin generar ({first})",
            "AI subtitles: {} of {total} not generated ({first})",
            problems.len()
        ));
    }
    if let Some(first) = notes.first() {
        parts.push(tr!(
            "Hablantes sin separar ({first})",
            "Speakers not separated ({first})"
        ));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// Qué pide la descarga sobre las voces. `None`: no marcarlas.
fn speaker_request(marks: &str, count: &str) -> Option<Speakers> {
    let marks = match marks.trim().to_ascii_lowercase().as_str() {
        "label" => Marks::Label,
        "dash" => Marks::Dash,
        _ => return None,
    };
    let count = count
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|n| (2..=MAX_SPEAKERS).contains(n));
    Some(Speakers { marks, count })
}

fn fail_or_cancel(handle: &MediaHandle, note: String) -> Result<Option<String>, String> {
    if handle.cancelled.load(Ordering::SeqCst) {
        return Err("Cancelado".into());
    }
    if let Ok(mut snap) = handle.state.try_lock() {
        snap.stage = None;
    }
    Ok(Some(note))
}

async fn set_stage(handle: &MediaHandle, stage: &str, percent: Option<f32>) {
    let mut snap = handle.state.lock().await;
    apply_stage(&mut snap, stage, percent);
}

/// Desde un callback síncrono: si el estado está ocupado se salta esta actualización.
fn set_stage_now(handle: &MediaHandle, stage: &str, percent: Option<f32>, eta: Option<u64>) {
    if let Ok(mut snap) = handle.state.try_lock() {
        apply_stage(&mut snap, stage, percent);
        snap.eta_secs = eta;
    }
}

fn apply_stage(
    snap: &mut crate::downloads::media::hub::MediaJobState,
    stage: &str,
    percent: Option<f32>,
) {
    snap.status = "transcribing".into();
    snap.stage = Some(stage.to_string());
    snap.down_speed = 0;
    snap.eta_secs = None;
    if let Some(percent) = percent {
        snap.percent = percent.clamp(0.0, 99.5);
    }
}

/// Tiempo restante por regla de tres con lo avanzado del total; con muy poco avance no se fía.
fn eta_secs(started: Instant, overall: f32) -> Option<u64> {
    let elapsed = started.elapsed().as_secs_f32();
    (overall >= 0.02 && elapsed >= 5.0)
        .then(|| (elapsed * (1.0 - overall) / overall).round() as u64)
}

/// Idioma que se pide a Whisper: el único elegido, o `auto` si hay varios o `all`.
fn request_language(sub_langs: &str) -> String {
    let codes: Vec<String> = sub_langs
        .split(',')
        .map(|part| {
            part.trim()
                .chars()
                .take_while(|c| c.is_ascii_alphabetic())
                .collect::<String>()
                .to_ascii_lowercase()
        })
        .filter(|code| !code.is_empty())
        .collect();
    match codes.as_slice() {
        [one] if one != "all" => one.clone(),
        _ => "auto".into(),
    }
}

async fn has_subtitles(app: &AppHandle, video: &Path, embed: bool) -> bool {
    if embed {
        // Si no se puede leer el vídeo no se toca.
        return match probe_tracks(app, &video.to_string_lossy()).await {
            Ok(probed) => probed.tracks.iter().any(|t| t.kind == "subtitle"),
            Err(_) => true,
        };
    }
    let (Some(dir), Some(stem)) = (video.parent(), video.file_stem()) else {
        return true;
    };
    let prefix = format!("{}.", stem.to_string_lossy());
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
            name.starts_with(&prefix) && SIDECAR_EXTS.contains(&ext.as_str())
        })
}

async fn write_result(
    app: &AppHandle,
    handle: &MediaHandle,
    video: &Path,
    transcript: &Transcript,
    mode: &str,
) -> Result<(), String> {
    let code = transcript.language.clone().unwrap_or_else(|| "und".into());
    let stem = video
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dir = video.parent().unwrap_or(Path::new("."));

    if mode == "embed" {
        let srt =
            String::from_utf8(write_format(&transcript.cues, "srt")?).map_err(|e| e.to_string())?;
        let srt = srt.trim_start_matches('\u{feff}').to_string();
        return embed_subs(app, handle, video, &[(code, srt)]).await;
    }
    let format = match mode {
        "vtt" | "ass" | "lrc" => mode,
        _ => "srt",
    };
    let bytes = write_format(&transcript.cues, format)?;
    // Se escribe aparte y se renombra: un corte a medias no deja un subtítulo truncado que
    // luego se dé por bueno.
    let target = dir.join(format!("{stem}.{code}.{format}"));
    let partial = dir.join(format!("{stem}.{code}.{format}.part"));
    std::fs::write(&partial, bytes)
        .and_then(|()| std::fs::rename(&partial, &target))
        .map_err(|e| {
            let _ = std::fs::remove_file(&partial);
            tr!(
                "No se pudo guardar el subtítulo: {e}",
                "Couldn't save the subtitle: {e}"
            )
        })
}

/// Mezcla subtítulos `(idioma, srt)` dentro del contenedor (sin recodificar audio ni vídeo).
async fn embed_subs(
    app: &AppHandle,
    handle: &MediaHandle,
    video: &Path,
    subs: &[(String, String)],
) -> Result<(), String> {
    let dir = video.parent().unwrap_or(Path::new("."));
    let stem = video
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = video
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let codec = match ext.as_str() {
        "mkv" => "srt",
        "webm" => "webvtt",
        _ => "mov_text",
    };
    let out_path = dir.join(format!("{stem}.godconv.{ext}"));
    let mut srt_paths = Vec::new();
    let mut args: Vec<String> = vec![
        "-y".into(),
        "-i".into(),
        video.to_string_lossy().into_owned(),
    ];
    for (index, (_, srt)) in subs.iter().enumerate() {
        let path = dir.join(format!("{stem}.godconv{index}.srt"));
        std::fs::write(&path, srt).map_err(|e| e.to_string())?;
        args.push("-i".into());
        args.push(path.to_string_lossy().into_owned());
        srt_paths.push(path);
    }
    args.extend(["-map".into(), "0".into()]);
    for index in 0..subs.len() {
        args.extend(["-map".into(), (index + 1).to_string()]);
    }
    args.extend(["-c".into(), "copy".into(), "-c:s".into(), codec.into()]);
    for (index, (code, _)) in subs.iter().enumerate() {
        args.push(format!("-metadata:s:s:{index}"));
        args.push(format!("language={}", iso3(code)));
    }
    args.push(out_path.to_string_lossy().into_owned());
    let result = run_ffmpeg_watch(app, args, &handle.cancelled, |_| {}).await;
    for path in &srt_paths {
        let _ = std::fs::remove_file(path);
    }
    if let Err(err) = result {
        let _ = std::fs::remove_file(&out_path);
        return Err(tr!(
            "No se pudo incrustar el subtítulo: {err}",
            "Couldn't embed the subtitle: {err}"
        ));
    }
    // `rename` sustituye el original de una vez: no hay momento sin vídeo si se corta.
    std::fs::rename(&out_path, video).map_err(|e| e.to_string())
}

/// Incrusta los `.srt` que dejó la pasada de subtítulos y los borra (modo "En el vídeo").
async fn embed_downloaded(
    app: &AppHandle,
    handle: &MediaHandle,
    video: &Path,
) -> Result<(), String> {
    let (Some(dir), Some(stem)) = (video.parent(), video.file_stem()) else {
        return Ok(());
    };
    let prefix = format!("{}.", stem.to_string_lossy());
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(code) = name
            .strip_prefix(&prefix)
            .and_then(|rest| rest.strip_suffix(".srt"))
            .filter(|code| !code.is_empty() && !code.starts_with("godconv"))
        {
            found.push((code.to_string(), entry.path()));
        }
    }
    if found.is_empty() {
        return Ok(());
    }
    let mut subs = Vec::new();
    for (code, path) in &found {
        let text = std::fs::read(path)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .map_err(|e| e.to_string())?;
        subs.push((code.clone(), text));
    }
    embed_subs(app, handle, video, &subs).await?;
    for (_, path) in &found {
        let _ = std::fs::remove_file(path);
    }
    Ok(())
}

fn iso3(code: &str) -> &str {
    match code {
        "es" => "spa",
        "en" => "eng",
        "fr" => "fra",
        "de" => "deu",
        "it" => "ita",
        "pt" => "por",
        "ja" => "jpn",
        "ko" => "kor",
        "zh" => "zho",
        "ru" => "rus",
        "ca" => "cat",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::{request_language, speaker_request, summary};
    use crate::transcribe::{Marks, Speakers};

    #[test]
    fn reads_speaker_options() {
        assert_eq!(speaker_request("off", "3"), None);
        assert_eq!(speaker_request("", "auto"), None);
        assert_eq!(
            speaker_request("label", "auto"),
            Some(Speakers {
                marks: Marks::Label,
                count: None
            })
        );
        assert_eq!(
            speaker_request("dash", "3"),
            Some(Speakers {
                marks: Marks::Dash,
                count: Some(3)
            })
        );
        assert_eq!(speaker_request("label", "1").unwrap().count, None);
        assert_eq!(speaker_request("label", "99").unwrap().count, None);
    }

    #[test]
    fn summary_reports_failures_and_unseparated_voices() {
        assert_eq!(summary(&[], &[], 2), None);
        assert_eq!(
            summary(&["a: no se oye voz".into()], &[], 2).as_deref(),
            Some("Subtítulos por IA: 1 de 2 sin generar (a: no se oye voz)")
        );
        assert_eq!(
            summary(&["a: x".into()], &["b: y".into()], 2).as_deref(),
            Some("Subtítulos por IA: 1 de 2 sin generar (a: x) · Hablantes sin separar (b: y)")
        );
    }

    #[test]
    fn summary_in_english() {
        crate::i18n::tests::english();
        assert_eq!(
            summary(&["a: x".into()], &["b: y".into()], 2).as_deref(),
            Some("AI subtitles: 1 of 2 not generated (a: x) · Speakers not separated (b: y)")
        );
    }

    #[test]
    fn picks_language_for_whisper() {
        assert_eq!(request_language("es.*"), "es");
        assert_eq!(request_language("pt-BR.*"), "pt");
        assert_eq!(request_language("es.*,en.*"), "auto");
        assert_eq!(request_language("all"), "auto");
        assert_eq!(request_language(""), "auto");
    }
}
