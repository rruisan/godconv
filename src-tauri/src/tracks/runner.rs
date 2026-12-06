//! Recorre los vídeos de una tanda y saca de cada uno las pistas pedidas.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use tauri::AppHandle;

use crate::infra::ffmpeg::run_ffmpeg_watch;
use crate::infra::throttle::take_turn;
use crate::ocr;
use crate::probe::{is_video_path, probe_tracks, TrackInfo};
use crate::tracks::codecs::input_args;
use crate::tracks::control::ExtractControl;
use crate::tracks::files::{cleanup, finished_output, remove_stale_temps};
use crate::tracks::job::{finish_job, plan_job, Step, TrackJob};
use crate::tracks::naming::{track_label, unique_track_path_in};
use crate::tracks::notes::Notes;
use crate::tracks::plan::ExtractPlan;
use crate::tracks::verify::verify_track;

pub(super) const CANCELLED: &str = "Cancelado";

pub struct ExtractOutcome {
    pub files: Vec<String>,
    pub notes: Vec<String>,
    /// Idiomas (BCP-47) cuyo OCR fue aproximado o no se hizo por falta de paquete.
    pub ocr_langs: Vec<String>,
    pub error: Option<String>,
    pub cancelled: bool,
}

pub async fn extract_tracks_from_videos(
    app: &AppHandle,
    videos: &[PathBuf],
    plan: &ExtractPlan,
    ctl: &ExtractControl,
) -> ExtractOutcome {
    let videos: Vec<&PathBuf> = videos
        .iter()
        .filter(|video| video.is_file() && is_video_path(video))
        .collect();
    let mut files = Vec::new();
    let mut errors = Vec::new();
    let mut notes = Notes::default();
    let mut used_names: HashSet<String> = HashSet::new();
    let installed_ocr = if plan.wants_subs() && !plan.subs_original() {
        tauri::async_runtime::spawn_blocking(ocr::installed_languages)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let total = videos.len();
    for (i, video) in videos.iter().enumerate() {
        if ctl.is_cancelled() {
            break;
        }
        let prefix = if total > 1 {
            format!("{}/{} · ", i + 1, total)
        } else {
            String::new()
        };
        ctl.set_videos(i as u32 + 1, total as u32);
        let nested = total > 1;
        // El vídeo no se mueve: el torrent lo sigue compartiendo desde su sitio.
        let video = video.as_path();
        let ctx = VideoCtx {
            app,
            video,
            plan,
            ctl,
            prefix: &prefix,
            installed_ocr: &installed_ocr,
            nested,
        };
        let name = video
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(tr_str!("vídeo", "video"))
            .to_string();
        match extract_one(&ctx, &mut used_names, &mut notes).await {
            Ok((mut out, errs)) => {
                files.append(&mut out);
                errors.extend(errs.into_iter().map(|err| format!("{name}: {err}")));
            }
            Err(err) if err == CANCELLED => break,
            Err(err) => errors.push(format!("{name}: {err}")),
        }
    }

    let ocr_langs = notes.ocr_wanted.iter().cloned().collect();
    ExtractOutcome {
        files,
        ocr_langs,
        notes: notes.into_messages(total),
        error: if errors.is_empty() {
            None
        } else {
            Some(errors.join(" · "))
        },
        cancelled: ctl.is_cancelled(),
    }
}

pub(super) struct VideoCtx<'a> {
    pub(super) app: &'a AppHandle,
    video: &'a Path,
    pub(super) plan: &'a ExtractPlan,
    pub(super) ctl: &'a ExtractControl,
    pub(super) prefix: &'a str,
    pub(super) installed_ocr: &'a [String],
    /// Varios vídeos en la misma tanda: cada uno deja sus pistas en una subcarpeta.
    nested: bool,
}

impl VideoCtx<'_> {
    pub(super) fn track_path(
        &self,
        track: &TrackInfo,
        ext: &str,
        used: &mut HashSet<String>,
    ) -> PathBuf {
        unique_track_path_in(self.video, self.nested, track, ext, used)
    }
}

async fn extract_one(
    ctx: &VideoCtx<'_>,
    used: &mut HashSet<String>,
    notes: &mut Notes,
) -> Result<(Vec<String>, Vec<String>), String> {
    let video = ctx.video;
    remove_stale_temps(video);
    ctx.ctl
        .set_stage(tr!("{}leyendo pistas", "{}reading tracks", ctx.prefix));
    let probed = probe_tracks(ctx.app, &video.to_string_lossy()).await?;
    let duration_ms = probed.duration_ms;

    if ctx.plan.wants_subs() && !probed.tracks.iter().any(|t| t.kind == "subtitle") {
        notes.no_subs += 1;
    }
    if ctx.plan.wants_audio() && !probed.tracks.iter().any(|t| t.kind == "audio") {
        notes.no_audio += 1;
    }

    let mut errors = Vec::new();
    let mut jobs = Vec::new();
    for track in probed.tracks {
        let wanted = match track.kind.as_str() {
            "audio" => ctx.plan.wants_audio(),
            "subtitle" => ctx.plan.wants_subs(),
            _ => false,
        };
        if !wanted {
            continue;
        }
        match plan_job(ctx, track.clone(), used, notes) {
            Ok(job) => jobs.push(job),
            Err(err) => errors.push(format!("{}: {err}", track_label(&track))),
        }
    }
    // Lo que una tanda anterior (cortada al cerrar la app) ya dejó terminado no se rehace.
    let mut files = Vec::new();
    jobs.retain(|job| match finished_output(job) {
        Some(path) => {
            files.push(path.to_string_lossy().into_owned());
            false
        }
        None => true,
    });
    if !files.is_empty() {
        notes.reused += 1;
    }
    if jobs.is_empty() {
        return Ok((files, errors));
    }

    if ctx.nested {
        for job in &jobs {
            if let Some(dir) = job.output.parent() {
                std::fs::create_dir_all(dir).map_err(|e| {
                    tr!(
                        "No se pudo crear la carpeta de salida: {e}",
                        "Couldn't create the output folder: {e}"
                    )
                })?;
            }
        }
    }

    let results = run_jobs(ctx, &mut jobs, duration_ms).await;
    if ctx.ctl.is_cancelled() {
        cleanup(&jobs);
        return Err(CANCELLED.into());
    }

    let ocr_total = jobs
        .iter()
        .zip(&results)
        .filter(|(job, res)| res.is_ok() && matches!(job.step, Step::Ocr { .. }))
        .count();
    let mut ocr_index = 0usize;
    for (job, result) in jobs.iter().zip(results) {
        if let Err(err) = result {
            let _ = std::fs::remove_file(&job.tmp);
            errors.push(format!("{}: {err}", track_label(&job.track)));
            continue;
        }
        if matches!(job.step, Step::Ocr { .. }) {
            ocr_index += 1;
        }
        match finish_job(ctx, job, duration_ms, used, notes, (ocr_index, ocr_total)).await {
            Ok(Some(path)) => {
                match verify_track(ctx, &job.track, &path, duration_ms, notes).await {
                    Err(err) if err == CANCELLED => {
                        cleanup(&jobs);
                        return Err(CANCELLED.into());
                    }
                    _ => files.push(path.to_string_lossy().into_owned()),
                }
            }
            Ok(None) => {}
            Err(err) if err == CANCELLED => {
                cleanup(&jobs);
                return Err(CANCELLED.into());
            }
            Err(err) => errors.push(format!("{}: {err}", track_label(&job.track))),
        }
    }
    cleanup(&jobs);
    if files.is_empty() && !errors.is_empty() {
        return Err(errors.join(" · "));
    }
    Ok((files, errors))
}

/// Una sola lectura del vídeo para todas las pistas; si esa pasada falla, se
/// reintenta pista a pista para que una rota no arrastre a las demás.
async fn run_jobs(
    ctx: &VideoCtx<'_>,
    jobs: &mut [TrackJob],
    duration_ms: Option<i64>,
) -> Vec<Result<(), String>> {
    let n = jobs.len();
    let encoders = jobs.iter().filter(|job| job.encodes).count();
    let turn = take_turn(ctx.video, encoders, &ctx.ctl.cancelled, |why| {
        ctx.ctl.set_stage(format!("{}{why}", ctx.prefix));
    })
    .await;
    let Some(_turn) = turn else {
        return vec![Err(CANCELLED.into()); n];
    };

    if n > 1 {
        let mut args = input_args(ctx.video);
        for job in jobs.iter() {
            args.extend(job.args.iter().cloned());
        }
        let what = tr!(
            "{}separando {n} pistas",
            "{}splitting {n} tracks",
            ctx.prefix
        );
        ctx.ctl.set_stage(what.clone());
        match run_ffmpeg_watch(ctx.app, args, &ctx.ctl.cancelled, |ms| {
            set_progress(ctx.ctl, &what, ms, duration_ms);
        })
        .await
        {
            Ok(()) => {
                return jobs
                    .iter()
                    .map(|job| {
                        if job.tmp.is_file() {
                            Ok(())
                        } else {
                            Err(tr!(
                                "ffmpeg no generó el archivo",
                                "ffmpeg didn't produce the file"
                            ))
                        }
                    })
                    .collect();
            }
            Err(_) if ctx.ctl.is_cancelled() => return vec![Err(CANCELLED.into()); n],
            Err(_) => cleanup(jobs),
        }
    }

    let mut results = Vec::with_capacity(n);
    for (i, job) in jobs.iter_mut().enumerate() {
        if ctx.ctl.is_cancelled() {
            results.push(Err(CANCELLED.into()));
            continue;
        }
        let what = tr!("{}pista {}/{n}", "{}track {}/{n}", ctx.prefix, i + 1);
        ctx.ctl.set_stage(what.clone());
        let mut result = run_single(ctx, &job.args, &what, duration_ms).await;
        if result.is_err() && !ctx.ctl.is_cancelled() {
            if let Some((alt, alt_tmp, alt_args)) = job.fallback.take() {
                let _ = std::fs::remove_file(&job.tmp);
                if run_single(ctx, &alt_args, &what, duration_ms).await.is_ok() {
                    job.output = alt;
                    job.tmp = alt_tmp;
                    result = Ok(());
                }
            }
        }
        results.push(result);
    }
    results
}

async fn run_single(
    ctx: &VideoCtx<'_>,
    output_args: &[String],
    what: &str,
    duration_ms: Option<i64>,
) -> Result<(), String> {
    let mut args = input_args(ctx.video);
    args.extend(output_args.iter().cloned());
    run_ffmpeg_watch(ctx.app, args, &ctx.ctl.cancelled, |ms| {
        set_progress(ctx.ctl, what, ms, duration_ms);
    })
    .await
}

fn set_progress(ctl: &ExtractControl, what: &str, out_ms: i64, duration_ms: Option<i64>) {
    match duration_ms.filter(|d| *d > 0) {
        Some(total) => {
            let pct = ((out_ms as f64 / total as f64) * 100.0).clamp(0.0, 99.0) as u32;
            ctl.set_stage_percent(what, pct);
        }
        None => ctl.set_stage(what),
    }
}
