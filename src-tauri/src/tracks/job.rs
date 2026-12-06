//! Plan de cada pista (argumentos de ffmpeg) y su remate (texto, OCR o copia).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::formats::{audio, subtitles};
use crate::ocr::{self, OcrLanguage};
use crate::probe::TrackInfo;
use crate::tracks::codecs::{
    copy_args, ffmpeg_sub_codec, is_pgs, muxer_args, needs_aac_bsf, original_sub_ext, output_ext,
    sub_args,
};
use crate::tracks::files::{finalize, tmp_beside, write_atomic};
use crate::tracks::naming::{lang_label, track_label};
use crate::tracks::notes::Notes;
use crate::tracks::runner::{VideoCtx, CANCELLED};

pub(super) enum Step {
    /// ffmpeg deja el archivo final tal cual.
    Direct,
    /// ffmpeg deja un SRT que se reescribe al formato pedido.
    SrtTo(String),
    /// ffmpeg deja un .sup de PGS que pasa por OCR.
    Ocr { format: String, engine: String },
}

pub(super) struct TrackJob {
    pub(super) track: TrackInfo,
    pub(super) output: PathBuf,
    pub(super) tmp: PathBuf,
    /// Opciones de salida de ffmpeg (sin `-i`), terminadas en `tmp`.
    pub(super) args: Vec<String>,
    pub(super) step: Step,
    /// Alternativa si la copia directa falla (AAC suelto → .mka).
    pub(super) fallback: Option<(PathBuf, PathBuf, Vec<String>)>,
    /// Recodifica audio: ocupa un hilo de CPU mientras dura la pasada.
    pub(super) encodes: bool,
    /// Si su archivo final ya existe (de una tanda anterior cortada), vale tal cual.
    /// No vale el OCR aproximado: con el paquete del idioma ya instalado se rehace.
    pub(super) reusable: bool,
}

pub(super) fn plan_job(
    ctx: &VideoCtx<'_>,
    track: TrackInfo,
    used: &mut HashSet<String>,
    notes: &mut Notes,
) -> Result<TrackJob, String> {
    let map = format!("0:{}", track.index);
    let plan = ctx.plan;

    if track.kind == "audio" {
        if plan.keep_audio_as_is() {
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
                encodes: false,
                reusable: true,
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
            encodes: true,
            reusable: true,
        });
    }

    if track.is_bitmap {
        let is_pgs = is_pgs(&track.codec);
        let wants_text = !plan.subs_original();
        let language = (is_pgs && wants_text)
            .then(|| ocr::resolve_language(track.language.as_deref(), ctx.installed_ocr));
        let engine = match &language {
            Some(OcrLanguage::Exact { tag }) => Some(tag.clone()),
            Some(OcrLanguage::Approx { tag, wanted }) => {
                notes.approx.insert(lang_label(&track));
                notes.approx_engine.get_or_insert_with(|| tag.clone());
                notes.ocr_wanted.insert(wanted.clone());
                Some(tag.clone())
            }
            Some(OcrLanguage::Missing { wanted }) => {
                if ocr::packs::is_installable(wanted) {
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
            let exact = matches!(language, Some(OcrLanguage::Exact { .. }));
            let format = plan.subs.clone();
            let output = ctx.track_path(&track, subtitles::output_ext(&format)?, used);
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
                encodes: false,
                reusable: exact,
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
            encodes: false,
            reusable: true,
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
            encodes: false,
            reusable: true,
        });
    }

    let format = plan.subs.clone();
    let ext = subtitles::output_ext(&format)?;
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
            encodes: false,
            reusable: true,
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
        encodes: false,
        reusable: true,
    })
}

pub(super) async fn finish_job(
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
        return Err(tr!(
            "ffmpeg generó un archivo vacío",
            "ffmpeg produced an empty file"
        ));
    }

    match &job.step {
        Step::Direct => {
            finalize(&job.tmp, &job.output)?;
            Ok(Some(job.output.clone()))
        }
        Step::SrtTo(format) => {
            let bytes = std::fs::read(&job.tmp).map_err(|e| {
                tr!(
                    "No se pudo leer el SRT temporal: {e}",
                    "Couldn't read the temporary SRT: {e}"
                )
            })?;
            let cues = subtitles::parse_bytes(&bytes, "srt")?;
            if cues.is_empty() {
                notes.empty += 1;
                return Ok(None);
            }
            write_atomic(&job.output, &subtitles::write_format(&cues, format)?)?;
            Ok(Some(job.output.clone()))
        }
        Step::Ocr { format, engine } => {
            let bytes = std::fs::read(&job.tmp).map_err(|e| {
                tr!(
                    "No se pudo leer el PGS temporal: {e}",
                    "Couldn't read the temporary PGS: {e}"
                )
            })?;
            let what = tr!(
                "{}OCR subtítulo {ocr_index}/{ocr_total} ({})",
                "{}OCR subtitle {ocr_index}/{ocr_total} ({})",
                ctx.prefix,
                lang_label(&job.track)
            );
            ctx.ctl.set_stage(what.clone());
            let ctl = ctx.ctl.clone();
            let engine = engine.clone();
            let text_lang = job.track.language.as_deref().and_then(ocr::bcp47_for_iso);
            let result = tauri::async_runtime::spawn_blocking(move || {
                let last = AtomicU32::new(u32::MAX);
                ocr::ocr_sup_to_cues(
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
            .map_err(|e| tr!("El OCR se interrumpió: {e}", "OCR was interrupted: {e}"))
            .and_then(|r| r);

            match result {
                Ok(cues) => {
                    write_atomic(&job.output, &subtitles::write_format(&cues, format)?)?;
                    Ok(Some(job.output.clone()))
                }
                Err(_) if ctx.ctl.is_cancelled() => Err(CANCELLED.into()),
                Err(err) => {
                    // Sin texto reconocible (p. ej. solo carteles), el original sigue valiendo.
                    let sup = ctx.track_path(&job.track, "sup", used);
                    finalize(&job.tmp, &sup)?;
                    notes.ocr_failed.push(tr!(
                        "{}: el OCR falló ({err}); se guardó la imagen original (.sup).",
                        "{}: OCR failed ({err}); the original image (.sup) was saved.",
                        track_label(&job.track)
                    ));
                    Ok(Some(sup))
                }
            }
        }
    }
}
