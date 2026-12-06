//! Cada pista extraída se comprueba antes de darla por buena: el audio se decodifica
//! entero y se compara su duración con la del vídeo; los subtítulos se leen y se mira
//! que sus tiempos encajen en el vídeo.

use std::path::Path;

use crate::integrity::{self, CheckOptions, Depth, FileKind, Verdict};
use crate::probe::TrackInfo;
use crate::tracks::naming::track_label;
use crate::tracks::notes::Notes;
use crate::tracks::runner::{VideoCtx, CANCELLED};

pub(super) async fn verify_track(
    ctx: &VideoCtx<'_>,
    track: &TrackInfo,
    path: &Path,
    duration_ms: Option<i64>,
    notes: &mut Notes,
) -> Result<(), String> {
    let expected = duration_ms.filter(|d| *d > 0).map(|d| d as f64 / 1000.0);
    let kind = integrity::kind_of_path(path);
    if kind == FileKind::Other {
        return Ok(());
    }
    let what = tr!(
        "{}verificando {}",
        "{}verifying {}",
        ctx.prefix,
        track_label(track)
    );
    ctx.ctl.set_stage(what.clone());
    let opts = CheckOptions {
        depth: Depth::Standard,
        // Los subtítulos se comparan con el vídeo dentro de la comprobación; el audio, después.
        expected_duration: (kind == FileKind::Subtitle).then_some(expected).flatten(),
        force: true,
        ..Default::default()
    };
    let ctl = ctx.ctl.clone();
    let on_progress = move |_: &str, pct: Option<u32>| match pct {
        Some(pct) => ctl.set_stage_percent(&what, pct),
        None => ctl.set_stage(what.clone()),
    };
    let mut report = integrity::check_file(ctx.app, path, &opts, &ctx.ctl.cancelled, &on_progress)
        .await
        .map_err(|_| CANCELLED.to_string())?;
    if kind == FileKind::Audio {
        integrity::compare_duration(&mut report, expected);
    }
    if report.verdict >= Verdict::Damaged {
        tracing::warn!(file = %report.path, "pista extraída dañada: {}", report.summary);
        notes.integrity.push(tr!(
            "{}: la pista extraída no pasó la verificación ({}).",
            "{}: the extracted track failed verification ({}).",
            track_label(track),
            report.summary
        ));
    } else if report.verdict == Verdict::Warning {
        tracing::info!(file = %report.path, "pista extraída con avisos: {}", report.summary);
    }
    Ok(())
}
