pub fn output_ext(format: &str) -> Result<&'static str, String> {
    Ok(match format.to_lowercase().as_str() {
        "mp3" => "mp3",
        "wav" => "wav",
        "flac" => "flac",
        "aac" => "aac",
        "m4a" => "m4a",
        "ogg" => "ogg",
        "opus" => "opus",
        "aiff" | "aif" => "aiff",
        "alac" => "m4a",
        "wma" => "wma",
        "ac3" => "ac3",
        "eac3" => "eac3",
        "amr" => "amr",
        "caf" => "caf",
        "mka" => "mka",
        "mp2" => "mp2",
        "au" => "au",
        "wv" => "wv",
        other => return Err(unsupported(other)),
    })
}

pub fn encode_args(format: &str, quality: &str) -> Result<Vec<String>, String> {
    encode_args_mapped(format, quality, "0:a:0")
}

pub fn encode_args_mapped(format: &str, quality: &str, map: &str) -> Result<Vec<String>, String> {
    let format = format.to_lowercase();
    let quality = quality.to_lowercase();
    let mut args = vec!["-vn".into(), "-sn".into(), "-map".into(), map.to_string()];

    match format.as_str() {
        "mp3" => {
            args.extend([
                "-ac".into(),
                "2".into(),
                "-c:a".into(),
                "libmp3lame".into(),
                "-b:a".into(),
                bitrate(&quality, "320k", "192k", "320k"),
            ]);
        }
        "wav" => {
            let sample = if quality == "original" || quality == "alta" {
                "pcm_s24le"
            } else {
                "pcm_s16le"
            };
            args.extend(["-c:a".into(), sample.into()]);
        }
        "flac" => {
            let level = if quality == "media" { "5" } else { "8" };
            args.extend([
                "-c:a".into(),
                "flac".into(),
                "-compression_level".into(),
                level.into(),
            ]);
        }
        "aac" | "m4a" => {
            args.extend([
                "-c:a".into(),
                "aac".into(),
                "-b:a".into(),
                bitrate(&quality, "256k", "160k", "320k"),
            ]);
        }
        "ogg" => {
            let q = if quality == "media" { "4" } else { "7" };
            args.extend(["-c:a".into(), "libvorbis".into(), "-q:a".into(), q.into()]);
        }
        "opus" => {
            args.extend([
                "-c:a".into(),
                "libopus".into(),
                "-b:a".into(),
                bitrate(&quality, "160k", "96k", "192k"),
            ]);
        }
        "aiff" | "aif" => {
            args.extend(["-c:a".into(), "pcm_s16be".into()]);
        }
        "alac" => {
            args.extend(["-c:a".into(), "alac".into()]);
        }
        "wma" => {
            args.extend([
                "-ac".into(),
                "2".into(),
                "-c:a".into(),
                "wmav2".into(),
                "-b:a".into(),
                bitrate(&quality, "192k", "128k", "320k"),
            ]);
        }
        "ac3" => {
            args.extend([
                "-c:a".into(),
                "ac3".into(),
                "-b:a".into(),
                bitrate(&quality, "640k", "384k", "640k"),
            ]);
        }
        "eac3" => {
            args.extend([
                "-c:a".into(),
                "eac3".into(),
                "-b:a".into(),
                bitrate(&quality, "768k", "384k", "1024k"),
            ]);
        }
        "amr" => {
            args.extend([
                "-c:a".into(),
                "libopencore_amrnb".into(),
                "-ar".into(),
                "8000".into(),
                "-ac".into(),
                "1".into(),
                "-b:a".into(),
                "12.2k".into(),
            ]);
        }
        "caf" => {
            args.extend(["-c:a".into(), "pcm_s16le".into()]);
        }
        "mka" => {
            args.extend([
                "-c:a".into(),
                "libopus".into(),
                "-b:a".into(),
                bitrate(&quality, "160k", "96k", "192k"),
            ]);
        }
        "mp2" => {
            args.extend([
                "-ac".into(),
                "2".into(),
                "-c:a".into(),
                "mp2".into(),
                "-b:a".into(),
                bitrate(&quality, "384k", "192k", "384k"),
            ]);
        }
        "au" => {
            args.extend(["-c:a".into(), "pcm_s16be".into()]);
        }
        "wv" => {
            args.extend(["-c:a".into(), "wavpack".into()]);
        }
        other => return Err(unsupported(other)),
    }

    Ok(args)
}

pub fn muxer(format: &str) -> Result<&'static str, String> {
    Ok(match format.to_lowercase().as_str() {
        "mp3" => "mp3",
        "wav" => "wav",
        "flac" => "flac",
        "aac" => "adts",
        "m4a" | "alac" => "ipod",
        "ogg" => "ogg",
        "opus" => "opus",
        "aiff" | "aif" => "aiff",
        "wma" => "asf",
        "ac3" => "ac3",
        "eac3" => "eac3",
        "amr" => "amr",
        "caf" => "caf",
        "mka" => "matroska",
        "mp2" => "mp2",
        "au" => "au",
        "wv" => "wv",
        other => return Err(unsupported(other)),
    })
}

fn unsupported(other: &str) -> String {
    tr!(
        "Formato de audio no soportado: {other}",
        "Unsupported audio format: {other}"
    )
}

fn bitrate(quality: &str, high: &str, medium: &str, original: &str) -> String {
    match quality {
        "media" => medium.into(),
        "original" => original.into(),
        _ => high.into(),
    }
}
