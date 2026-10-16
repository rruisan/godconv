use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::AppHandle;

use crate::audio;
use crate::ffmpeg::run_ffmpeg_watch;
use crate::ocr_packs;
use crate::pgs_ocr::{self, OcrLanguage};
use crate::probe::{is_video_path, probe_tracks, TrackInfo};
use crate::subs;

const CANCELLED: &str = "Cancelado";

pub struct ExtractOutcome {
    pub files: Vec<String>,
    pub notes: Vec<String>,
    /// Idiomas (BCP-47) cuyo OCR fue aproximado o no se hizo por falta de paquete.
    pub ocr_langs: Vec<String>,
    pub error: Option<String>,
    pub cancelled: bool,
}

/// Estado compartido entre un trabajo de extracción y la cola de descargas.
#[derive(Debug, Clone)]
pub struct ExtractControl {
    stage: Arc<Mutex<Option<String>>>,
    cancelled: Arc<AtomicBool>,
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

#[derive(Debug, Clone)]
pub struct ExtractPlan {
    pub audio: String,
    pub subs: String,
    pub audio_quality: String,
}

impl ExtractPlan {
    pub fn new(
        audio: impl Into<String>,
        subs: impl Into<String>,
        quality: impl Into<String>,
    ) -> Self {
        Self {
            audio: normalize_mode(&audio.into()),
            subs: normalize_mode(&subs.into()),
            audio_quality: {
                let q = quality.into().trim().to_ascii_lowercase();
                if q == "media" || q == "original" {
                    q
                } else {
                    "alta".into()
                }
            },
        }
    }

    pub fn wants_audio(&self) -> bool {
        wants_mode(&self.audio)
    }

    pub fn wants_subs(&self) -> bool {
        wants_mode(&self.subs)
    }

    pub fn audio_original(&self) -> bool {
        is_original(&self.audio)
    }

    pub fn subs_original(&self) -> bool {
        is_original(&self.subs)
    }
}

pub fn wants_mode(mode: &str) -> bool {
    let m = normalize_mode(mode);
    m != "none"
}

pub fn is_original(mode: &str) -> bool {
    matches!(normalize_mode(mode).as_str(), "original")
}

pub fn normalize_mode(mode: &str) -> String {
    let m = mode.trim().to_ascii_lowercase();
    match m.as_str() {
        "" | "none" | "false" | "0" => "none".into(),
        "true" | "copy" | "original" => "original".into(),
        other => other.to_string(),
    }
}

/// Avisos que no son errores; se agregan entre vídeos para no repetirlos por episodio.
#[derive(Default)]
struct Notes {
    approx: BTreeSet<String>,
    approx_engine: Option<String>,
    /// Idiomas (BCP-47) que no se leyeron con su propio paquete OCR.
    ocr_wanted: BTreeSet<String>,
    /// Sin paquete OCR, pero Windows lo ofrece.
    no_pack: BTreeSet<String>,
    /// Sin paquete OCR y Windows no tiene ninguno para ese idioma.
    no_ocr: BTreeSet<String>,
    ocr_failed: Vec<String>,
    vobsub: usize,
    empty: usize,
    no_subs: usize,
    no_audio: usize,
}

impl Notes {
    fn into_messages(self, videos: usize) -> Vec<String> {
        let mut out = Vec::new();
        if !self.approx.is_empty() {
            let langs = self.approx.into_iter().collect::<Vec<_>>().join(", ");
            let engine = self.approx_engine.unwrap_or_else(|| "otro idioma".into());
            out.push(format!(
                "OCR aproximado en {langs}: faltaba su paquete de reconocimiento y se usó {engine}. \
                 Instala el paquete OCR para un texto exacto."
            ));
        }
        if !self.no_pack.is_empty() {
            let langs = self.no_pack.into_iter().collect::<Vec<_>>().join(", ");
            out.push(format!(
                "Subtítulos en {langs} guardados como imagen (.sup) porque falta su paquete OCR."
            ));
        }
        if !self.no_ocr.is_empty() {
            let langs = self.no_ocr.into_iter().collect::<Vec<_>>().join(", ");
            out.push(format!(
                "Subtítulos en {langs} guardados como imagen (.sup): Windows no tiene OCR para ese idioma."
            ));
        }
        out.extend(self.ocr_failed);
        if self.vobsub > 0 {
            out.push(format!(
                "{} subtítulos VobSub/DVB guardados como .mks: de ese formato de imagen no se saca texto.",
                self.vobsub
            ));
        }
        if self.empty > 0 {
            out.push(format!("{} pistas de subtítulos venían vacías y se omitieron.", self.empty));
        }
        let scope = |n: usize| {
            if videos <= 1 {
                "El vídeo".to_string()
            } else {
                format!("{n} de {videos} vídeos")
            }
        };
        if self.no_subs > 0 {
            out.push(format!("{} no trae subtítulos.", scope(self.no_subs)));
        }
        if self.no_audio > 0 {
            out.push(format!("{} no trae pistas de audio.", scope(self.no_audio)));
        }
        out
    }
}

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
                    .and_then(pgs_ocr::bcp47_for_iso)
                    .map(String::from);
                if !out.contains(&lang) {
                    out.push(lang);
                }
            }
        }
    }
    out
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
        tauri::async_runtime::spawn_blocking(pgs_ocr::installed_languages)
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
            .unwrap_or("vídeo")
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

struct VideoCtx<'a> {
    app: &'a AppHandle,
    video: &'a Path,
    plan: &'a ExtractPlan,
    ctl: &'a ExtractControl,
    prefix: &'a str,
    installed_ocr: &'a [String],
    /// Varios vídeos en la misma tanda: cada uno deja sus pistas en una subcarpeta.
    nested: bool,
}

impl VideoCtx<'_> {
    fn track_path(&self, track: &TrackInfo, ext: &str, used: &mut HashSet<String>) -> PathBuf {
        unique_track_path_in(self.video, self.nested, track, ext, used)
    }
}

enum Step {
    /// ffmpeg deja el archivo final tal cual.
    Direct,
    /// ffmpeg deja un SRT que se reescribe al formato pedido.
    SrtTo(String),
    /// ffmpeg deja un .sup de PGS que pasa por OCR.
    Ocr { format: String, engine: String },
}

struct TrackJob {
    track: TrackInfo,
    output: PathBuf,
    tmp: PathBuf,
    /// Opciones de salida de ffmpeg (sin `-i`), terminadas en `tmp`.
    args: Vec<String>,
    step: Step,
    /// Alternativa si la copia directa falla (AAC suelto → .mka).
    fallback: Option<(PathBuf, PathBuf, Vec<String>)>,
}

async fn extract_one(
    ctx: &VideoCtx<'_>,
    used: &mut HashSet<String>,
    notes: &mut Notes,
) -> Result<(Vec<String>, Vec<String>), String> {
    let video = ctx.video;
    remove_stale_temps(video);
    ctx.ctl.set_stage(format!("{}leyendo pistas", ctx.prefix));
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
    if jobs.is_empty() {
        return Ok((Vec::new(), errors));
    }

    if ctx.nested {
        for job in &jobs {
            if let Some(dir) = job.output.parent() {
                std::fs::create_dir_all(dir)
                    .map_err(|e| format!("No se pudo crear la carpeta de salida: {e}"))?;
            }
        }
    }

    let results = run_jobs(ctx, &mut jobs, duration_ms).await;
    if ctx.ctl.is_cancelled() {
        cleanup(&jobs);
        return Err(CANCELLED.into());
    }

    let mut files = Vec::new();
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
            Ok(Some(path)) => files.push(path.to_string_lossy().into_owned()),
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

fn plan_job(
    ctx: &VideoCtx<'_>,
    track: TrackInfo,
    used: &mut HashSet<String>,
    notes: &mut Notes,
) -> Result<TrackJob, String> {
    let map = format!("0:{}", track.index);
    let plan = ctx.plan;

    if track.kind == "audio" {
        if plan.audio_original() {
            let ext = output_ext(&track).unwrap_or("mka");
            let output = ctx.track_path(&track, ext, used);
            let tmp = tmp_beside(&output);
            let mut args = copy_args(&map, "a");
            if needs_aac_bsf(&track.codec) && ext == "m4a" {
                args.extend(["-bsf:a".into(), "aac_adtstoasc".into()]);
            }
            args.extend(muxer_args(ext, &tmp));
            let fallback = (ext != "mka").then(|| {
                let alt = ctx.track_path(&track, "mka", used);
                let alt_tmp = tmp_beside(&alt);
                let mut alt_args = copy_args(&map, "a");
                alt_args.extend(muxer_args("mka", &alt_tmp));
                (alt, alt_tmp, alt_args)
            });
            return Ok(TrackJob {
                track,
                output,
                tmp,
                args,
                step: Step::Direct,
                fallback,
            });
        }
        let ext = audio::output_ext(&plan.audio)?;
        let output = ctx.track_path(&track, ext, used);
        let tmp = tmp_beside(&output);
        let mut args = audio::encode_args_mapped(&plan.audio, &plan.audio_quality, &map)?;
        args.extend([
            "-dn".into(),
            "-map_chapters".into(),
            "-1".into(),
            "-f".into(),
            audio::muxer(&plan.audio)?.into(),
        ]);
        args.push(tmp.to_string_lossy().into_owned());
        return Ok(TrackJob {
            track,
            output,
            tmp,
            args,
            step: Step::Direct,
            fallback: None,
        });
    }

    if track.is_bitmap {
        let is_pgs = is_pgs(&track.codec);
        let wants_text = !plan.subs_original();
        let language = (is_pgs && wants_text)
            .then(|| pgs_ocr::resolve_language(track.language.as_deref(), ctx.installed_ocr));
        let engine = match &language {
            Some(OcrLanguage::Exact { tag }) => Some(tag.clone()),
            Some(OcrLanguage::Approx { tag, wanted }) => {
                notes.approx.insert(lang_label(&track));
                notes.approx_engine.get_or_insert_with(|| tag.clone());
                notes.ocr_wanted.insert(wanted.clone());
                Some(tag.clone())
            }
            Some(OcrLanguage::Missing { wanted }) => {
                if ocr_packs::is_installable(wanted) {
                    notes.no_pack.insert(lang_label(&track));
                    notes.ocr_wanted.insert(wanted.clone());
                } else {
                    notes.no_ocr.insert(lang_label(&track));
                }
                None
            }
            None => None,
        };
        if let Some(engine) = engine {
            let format = plan.subs.clone();
            let output = ctx.track_path(&track, subs::output_ext(&format)?, used);
            let tmp = output.with_extension("godtmp.sup");
            let mut args = copy_args(&map, "s");
            args.extend(muxer_args("sup", &tmp));
            return Ok(TrackJob {
                track,
                output,
                tmp,
                args,
                step: Step::Ocr { format, engine },
                fallback: None,
            });
        }
        if !is_pgs && wants_text {
            notes.vobsub += 1;
        }
        let ext = if is_pgs { "sup" } else { "mks" };
        let output = ctx.track_path(&track, ext, used);
        let tmp = tmp_beside(&output);
        let mut args = copy_args(&map, "s");
        args.extend(muxer_args(ext, &tmp));
        return Ok(TrackJob {
            track,
            output,
            tmp,
            args,
            step: Step::Direct,
            fallback: None,
        });
    }

    if plan.subs_original() {
        let (ext, codec) = match original_sub_ext(&track.codec) {
            Some(ext) => (ext, "copy"),
            // mov_text y similares no tienen muxer propio: se pasan a SRT.
            None => ("srt", "srt"),
        };
        let output = ctx.track_path(&track, ext, used);
        let tmp = tmp_beside(&output);
        let mut args = sub_args(&map, codec);
        args.extend(muxer_args(ext, &tmp));
        return Ok(TrackJob {
            track,
            output,
            tmp,
            args,
            step: Step::Direct,
            fallback: None,
        });
    }

    let format = plan.subs.clone();
    let ext = subs::output_ext(&format)?;
    let output = ctx.track_path(&track, ext, used);
    if let Some(codec) = ffmpeg_sub_codec(&format) {
        let tmp = tmp_beside(&output);
        let mut args = sub_args(&map, codec);
        args.extend(muxer_args(ext, &tmp));
        return Ok(TrackJob {
            track,
            output,
            tmp,
            args,
            step: Step::Direct,
            fallback: None,
        });
    }
    let tmp = output.with_extension("godtmp.srt");
    let mut args = sub_args(&map, "srt");
    args.extend(muxer_args("srt", &tmp));
    Ok(TrackJob {
        track,
        output,
        tmp,
        args,
        step: Step::SrtTo(format),
        fallback: None,
    })
}

/// Una sola lectura del vídeo para todas las pistas; si esa pasada falla, se
/// reintenta pista a pista para que una rota no arrastre a las demás.
async fn run_jobs(
    ctx: &VideoCtx<'_>,
    jobs: &mut [TrackJob],
    duration_ms: Option<i64>,
) -> Vec<Result<(), String>> {
    let n = jobs.len();
    if n > 1 {
        let mut args = input_args(ctx.video);
        for job in jobs.iter() {
            args.extend(job.args.iter().cloned());
        }
        let what = format!("{}separando {n} pistas", ctx.prefix);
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
                            Err("ffmpeg no generó el archivo".into())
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
        let what = format!("{}pista {}/{n}", ctx.prefix, i + 1);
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

async fn finish_job(
    ctx: &VideoCtx<'_>,
    job: &TrackJob,
    duration_ms: Option<i64>,
    used: &mut HashSet<String>,
    notes: &mut Notes,
    (ocr_index, ocr_total): (usize, usize),
) -> Result<Option<PathBuf>, String> {
    let size = std::fs::metadata(&job.tmp).map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        let _ = std::fs::remove_file(&job.tmp);
        if job.track.kind == "subtitle" {
            notes.empty += 1;
            return Ok(None);
        }
        return Err("ffmpeg generó un archivo vacío".into());
    }

    match &job.step {
        Step::Direct => {
            finalize(&job.tmp, &job.output)?;
            Ok(Some(job.output.clone()))
        }
        Step::SrtTo(format) => {
            let bytes = std::fs::read(&job.tmp)
                .map_err(|e| format!("No se pudo leer el SRT temporal: {e}"))?;
            let cues = subs::parse_bytes(&bytes, "srt")?;
            if cues.is_empty() {
                notes.empty += 1;
                return Ok(None);
            }
            write_atomic(&job.output, &subs::write_format(&cues, format)?)?;
            Ok(Some(job.output.clone()))
        }
        Step::Ocr { format, engine } => {
            let bytes = std::fs::read(&job.tmp)
                .map_err(|e| format!("No se pudo leer el PGS temporal: {e}"))?;
            let what = format!(
                "{}OCR subtítulo {ocr_index}/{ocr_total} ({})",
                ctx.prefix,
                lang_label(&job.track)
            );
            ctx.ctl.set_stage(what.clone());
            let ctl = ctx.ctl.clone();
            let engine = engine.clone();
            let text_lang = job.track.language.as_deref().and_then(pgs_ocr::bcp47_for_iso);
            let result = tauri::async_runtime::spawn_blocking(move || {
                let last = AtomicU32::new(u32::MAX);
                pgs_ocr::ocr_sup_to_cues(
                    &bytes,
                    duration_ms,
                    &ctl.cancelled,
                    &engine,
                    text_lang,
                    &|pct, _, _, _| {
                        let pct = pct.clamp(0.0, 100.0) as u32;
                        if last.swap(pct, Ordering::Relaxed) != pct {
                            ctl.set_stage_percent(&what, pct);
                        }
                    },
                )
            })
            .await
            .map_err(|e| format!("El OCR se interrumpió: {e}"))
            .and_then(|r| r);

            match result {
                Ok(cues) => {
                    write_atomic(&job.output, &subs::write_format(&cues, format)?)?;
                    Ok(Some(job.output.clone()))
                }
                Err(_) if ctx.ctl.is_cancelled() => Err(CANCELLED.into()),
                Err(err) => {
                    // Sin texto reconocible (p. ej. solo carteles), el original sigue valiendo.
                    let sup = ctx.track_path(&job.track, "sup", used);
                    finalize(&job.tmp, &sup)?;
                    notes.ocr_failed.push(format!(
                        "{}: el OCR falló ({err}); se guardó la imagen original (.sup).",
                        track_label(&job.track)
                    ));
                    Ok(Some(sup))
                }
            }
        }
    }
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

fn input_args(video: &Path) -> Vec<String> {
    vec![
        "-y".into(),
        "-i".into(),
        video.to_string_lossy().into_owned(),
    ]
}

fn copy_args(map: &str, kind: &str) -> Vec<String> {
    vec![
        "-map".into(),
        map.into(),
        "-map_metadata".into(),
        "-1".into(),
        "-map_chapters".into(),
        "-1".into(),
        format!("-c:{kind}"),
        "copy".into(),
    ]
}

fn sub_args(map: &str, codec: &str) -> Vec<String> {
    vec![
        "-map".into(),
        map.into(),
        "-map_chapters".into(),
        "-1".into(),
        "-c:s".into(),
        codec.into(),
    ]
}

fn muxer_args(ext: &str, tmp: &Path) -> Vec<String> {
    vec![
        "-f".into(),
        muxer_for_ext(ext).into(),
        tmp.to_string_lossy().into_owned(),
    ]
}

fn muxer_for_ext(ext: &str) -> &'static str {
    match ext {
        "ac3" => "ac3",
        "eac3" => "eac3",
        "thd" => "truehd",
        "dts" => "dts",
        "flac" => "flac",
        "mp3" => "mp3",
        "mp2" => "mp2",
        "m4a" => "ipod",
        "opus" => "opus",
        "ogg" => "ogg",
        "wma" => "asf",
        "wav" => "wav",
        "srt" => "srt",
        "vtt" => "webvtt",
        "ass" => "ass",
        "sup" => "sup",
        _ => "matroska",
    }
}

fn ffmpeg_sub_codec(format: &str) -> Option<&'static str> {
    match format.trim().to_ascii_lowercase().as_str() {
        "srt" => Some("srt"),
        "vtt" | "webvtt" => Some("webvtt"),
        "ass" => Some("ass"),
        _ => None,
    }
}

fn is_pgs(codec: &str) -> bool {
    matches!(codec, "hdmv_pgs_subtitle" | "pgssub")
}

fn cleanup(jobs: &[TrackJob]) {
    for job in jobs {
        let _ = std::fs::remove_file(&job.tmp);
        if let Some((_, alt_tmp, _)) = &job.fallback {
            let _ = std::fs::remove_file(alt_tmp);
        }
    }
}

/// Restos de una extracción cortada (cierre de la app, corte de luz…).
fn remove_stale_temps(video: &Path) {
    let (Some(dir), Some(stem)) = (video.parent(), video.file_stem().and_then(|s| s.to_str()))
    else {
        return;
    };
    for dir in [dir.to_path_buf(), dir.join(stem)] {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(stem) && name.contains(".godtmp.") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

fn write_atomic(output: &Path, body: &[u8]) -> Result<(), String> {
    let tmp = tmp_beside(output);
    std::fs::write(&tmp, body).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("No se pudo escribir el subtítulo: {e}")
    })?;
    finalize(&tmp, output)
}

fn finalize(tmp: &Path, output: &Path) -> Result<(), String> {
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("No se pudo crear la carpeta de salida: {e}"))?;
    }
    if output.exists() {
        let _ = std::fs::remove_file(output);
    }
    std::fs::rename(tmp, output).or_else(|_| {
        std::fs::copy(tmp, output)
            .map(|_| {
                let _ = std::fs::remove_file(tmp);
            })
            .map_err(|e| format!("No se pudo guardar el archivo extraído: {e}"))
    })
}

fn tmp_beside(output: &Path) -> PathBuf {
    match output.extension().and_then(|e| e.to_str()) {
        Some(ext) => output.with_extension(format!("godtmp.{ext}")),
        None => output.with_extension("godtmp.bin"),
    }
}

pub fn torrent_file_path(output_dir: &str, name: &str) -> PathBuf {
    let mut path = PathBuf::from(output_dir);
    for segment in name.split(['/', '\\']) {
        let segment = segment.trim();
        if segment.is_empty() || segment == "." || segment == ".." {
            continue;
        }
        path.push(segment);
    }
    path
}

/// Extensión con la que se guarda la pista copiada tal cual.
fn output_ext(track: &TrackInfo) -> Option<&'static str> {
    if track.kind == "subtitle" {
        if track.is_bitmap {
            return Some(if is_pgs(&track.codec) { "sup" } else { "mks" });
        }
        return original_sub_ext(&track.codec).or(Some("srt"));
    }
    Some(match track.codec.as_str() {
        "ac3" => "ac3",
        "eac3" => "eac3",
        "truehd" | "mlp" => "thd",
        "dts" | "dca" => "dts",
        "flac" => "flac",
        "mp3" => "mp3",
        "mp2" => "mp2",
        "aac" | "mp4a" => "m4a",
        "opus" => "opus",
        "vorbis" => "ogg",
        "wmav1" | "wmav2" => "wma",
        "pcm_s16le" | "pcm_s24le" | "pcm_s32le" => "wav",
        "alac" => "m4a",
        _ => "mka",
    })
}

fn original_sub_ext(codec: &str) -> Option<&'static str> {
    match codec {
        "ass" | "ssa" => Some("ass"),
        "webvtt" => Some("vtt"),
        "subrip" | "srt" => Some("srt"),
        _ => None,
    }
}

fn needs_aac_bsf(codec: &str) -> bool {
    matches!(codec, "aac" | "mp4a")
}

fn title_adds_info(title: &str, language: Option<&str>) -> bool {
    let lower = title.to_ascii_lowercase();
    const KEEP: &[&str] = &[
        "forced",
        "sdh",
        "cc",
        "commentary",
        "comment",
        "director",
        "signs",
        "songs",
        "description",
        "hearing",
        "karaoke",
        "dub",
        "original",
        "fan",
    ];
    if KEEP.iter().any(|key| lower.contains(key)) {
        return true;
    }
    language.is_none()
}

/// `Peli.spa.forced`, `Peli.eng.sdh`, `Peli.eng.commentary`… sin extensión.
fn track_basename(stem: &str, track: &TrackInfo) -> String {
    let mut parts = vec![stem.to_string()];
    let lang = track
        .language
        .as_deref()
        .map(slug)
        .filter(|s| !s.is_empty() && s != "und" && s != "unk");
    if let Some(lang) = &lang {
        parts.push(lang.clone());
    }
    if track.kind == "subtitle" && track.forced {
        parts.push("forced".into());
    }
    if track.kind == "subtitle" && track.hearing_impaired {
        parts.push("sdh".into());
    }
    if let Some(title) = track.title.as_deref().map(slug).filter(|s| !s.is_empty()) {
        if title_adds_info(&title, lang.as_deref()) && !parts[1..].contains(&title) {
            parts.push(title);
        }
    }
    if parts.len() == 1 {
        let prefix = if track.kind == "subtitle" { "s" } else { "a" };
        parts.push(format!("{prefix}{}", track.index));
    }
    parts.join(".")
}

/// Pistas repetidas (tres subtítulos `eng` sin título) → `.eng`, `.eng.2`, `.eng.3`.
#[cfg(test)]
fn unique_track_path(
    video: &Path,
    track: &TrackInfo,
    ext: &str,
    used: &mut HashSet<String>,
) -> PathBuf {
    unique_track_path_in(video, false, track, ext, used)
}

/// Carpeta de pistas del vídeo: `<carpeta>/<nombre del vídeo>/` (o la actual si ya está dentro).
fn nested_dir(video: &Path) -> PathBuf {
    let parent = video.parent().unwrap_or(Path::new(""));
    let stem = video.file_stem().unwrap_or_default();
    if parent.file_name() == Some(stem) {
        parent.to_path_buf()
    } else {
        parent.join(stem)
    }
}

/// Con `nested`, las pistas van a `<carpeta del vídeo>/<nombre del vídeo>/`.
fn unique_track_path_in(
    video: &Path,
    nested: bool,
    track: &TrackInfo,
    ext: &str,
    used: &mut HashSet<String>,
) -> PathBuf {
    let stem = video
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("pista");
    let base = track_basename(stem, track);
    let target_dir = if nested {
        nested_dir(video)
    } else {
        video.parent().unwrap_or(Path::new("")).to_path_buf()
    };
    for n in 1..10_000u32 {
        let name = if n == 1 {
            format!("{base}.{ext}")
        } else {
            format!("{base}.{n}.{ext}")
        };
        let candidate = target_dir.join(&name);
        if used.insert(candidate.to_string_lossy().to_lowercase()) {
            return candidate;
        }
    }
    target_dir.join(format!("{base}.{}.{ext}", uuid::Uuid::new_v4()))
}

fn lang_label(track: &TrackInfo) -> String {
    track
        .language
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "und" && *s != "unk")
        .map(str::to_uppercase)
        .unwrap_or_else(|| "sin idioma".into())
}

fn track_label(track: &TrackInfo) -> String {
    let kind = if track.kind == "subtitle" {
        "subtítulo"
    } else {
        "audio"
    };
    match (
        track.language.as_deref().filter(|s| !s.is_empty()),
        track.title.as_deref().filter(|s| !s.is_empty()),
    ) {
        (Some(lang), Some(title)) => format!("{kind} {lang} ({title})"),
        (Some(lang), None) => format!("{kind} {lang}"),
        (None, Some(title)) => format!("{kind} {title}"),
        _ => format!("{kind} #{}", track.index),
    }
}

fn slug(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        if ch.is_alphanumeric() {
            out.extend(ch.to_lowercase());
        } else if matches!(ch, ' ' | '-' | '_' | '.' | '+') {
            if !out.ends_with('-') {
                out.push('-');
            }
        }
    }
    out.trim_matches('-').chars().take(40).collect()
}

#[cfg(test)]
mod tests {
    use super::{
        is_original, output_ext, slug, track_basename, unique_track_path, wants_mode, ExtractPlan,
    };
    use crate::probe::TrackInfo;
    use std::collections::HashSet;
    use std::path::Path;

    fn track(
        kind: &str,
        codec: &str,
        language: Option<&str>,
        title: Option<&str>,
        index: u32,
    ) -> TrackInfo {
        TrackInfo {
            index,
            kind: kind.into(),
            codec: codec.into(),
            language: language.map(ToOwned::to_owned),
            title: title.map(ToOwned::to_owned),
            channels: None,
            is_bitmap: codec.contains("pgs") || codec.contains("dvd_subtitle"),
            forced: false,
            hearing_impaired: false,
        }
    }

    #[test]
    fn names_prefer_language_and_avoid_clashes() {
        let a = track("audio", "ac3", Some("spa"), Some("Español"), 1);
        let b = track("audio", "ac3", Some("spa"), Some("Director"), 2);
        assert_eq!(track_basename("Movie", &a), "Movie.spa");
        assert_eq!(track_basename("Movie", &b), "Movie.spa.director");
    }

    #[test]
    fn repeated_languages_get_numbered() {
        let video = Path::new("C:/x/Movie.mkv");
        let mut used = HashSet::new();
        let names: Vec<String> = (3..6)
            .map(|i| {
                let t = track("subtitle", "hdmv_pgs_subtitle", Some("eng"), None, i);
                unique_track_path(video, &t, "vtt", &mut used)
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(names, ["Movie.eng.vtt", "Movie.eng.2.vtt", "Movie.eng.3.vtt"]);
    }

    #[test]
    fn dispositions_tag_forced_and_sdh() {
        let mut t = track("subtitle", "subrip", Some("spa"), Some("Forced"), 4);
        t.forced = true;
        assert_eq!(track_basename("Movie", &t), "Movie.spa.forced");
        let mut s = track("subtitle", "subrip", Some("eng"), None, 5);
        s.hearing_impaired = true;
        assert_eq!(track_basename("Movie", &s), "Movie.eng.sdh");
    }

    #[test]
    fn bitmap_subs_keep_their_container() {
        let pgs = track("subtitle", "hdmv_pgs_subtitle", Some("spa"), None, 3);
        assert_eq!(output_ext(&pgs), Some("sup"));
        let vob = track("subtitle", "dvd_subtitle", Some("spa"), None, 4);
        assert_eq!(output_ext(&vob), Some("mks"));
    }

    #[test]
    fn modes_normalize_legacy_bools_and_formats() {
        assert!(!wants_mode("none"));
        assert!(!wants_mode("false"));
        assert!(wants_mode("original"));
        assert!(wants_mode("mp3"));
        assert!(is_original("true"));
        assert!(!is_original("srt"));
        let plan = ExtractPlan::new("MP3", "SRT", "media");
        assert_eq!(plan.audio, "mp3");
        assert_eq!(plan.subs, "srt");
        assert_eq!(plan.audio_quality, "media");
        assert!(!plan.audio_original());
    }

    #[test]
    fn slug_strips_junk() {
        assert_eq!(slug("Español"), "español");
        assert_eq!(slug("Forced / SDH"), "forced-sdh");
        assert_eq!(slug("und"), "und");
    }
}
