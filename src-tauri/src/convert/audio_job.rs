use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use tauri::AppHandle;
use tauri_plugin_shell::process::CommandChild;

use crate::convert::ffmpeg_run::run_ffmpeg_progress;
use crate::convert::output::{finalize, tmp_path};
use crate::formats::audio;
use crate::probe::ProbeResult;

pub(super) async fn convert_audio(
    app: &AppHandle,
    id: &str,
    input: &str,
    output: &Path,
    format: &str,
    quality: &str,
    probe: &ProbeResult,
    cancelled: Arc<AtomicBool>,
    child: Arc<Mutex<Option<CommandChild>>>,
) -> Result<(), String> {
    if !probe.has_audio && probe.kind != "audio" && probe.kind != "video" {
        return Err(tr!(
            "El archivo no contiene una pista de audio.",
            "The file has no audio track."
        ));
    }
    let tmp = tmp_path(output);
    let _ = std::fs::remove_file(&tmp);
    let mut args = vec!["-y".into(), "-i".into(), input.to_string()];
    args.extend(audio::encode_args(format, quality)?);
    args.extend(["-f".into(), audio::muxer(format)?.into()]);
    args.push(tmp.to_string_lossy().into_owned());

    run_ffmpeg_progress(app, args, probe.duration_ms, id, cancelled, child).await?;
    finalize(tmp, output)
}
