use crate::downloads::model::MediaDownloadOptions;

fn sanitize_audio_format(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "m4a" | "aac" => "m4a".into(),
        "opus" => "opus".into(),
        "flac" => "flac".into(),
        "wav" => "wav".into(),
        "ogg" | "vorbis" => "vorbis".into(),
        _ => "mp3".into(),
    }
}

fn video_height_limit(quality: &str) -> Option<&str> {
    match quality.trim() {
        "2160" | "1440" | "1080" | "720" | "480" | "360" => Some(quality.trim()),
        _ => None,
    }
}

pub(crate) fn video_format_selector(opts: &MediaDownloadOptions, has_ffmpeg: bool) -> String {
    let height = video_height_limit(&opts.quality);
    if !has_ffmpeg {
        return match height {
            Some(h) => format!("b[height<={h}]/b"),
            None => "b".into(),
        };
    }
    let (vext, aext) = match opts.container.as_str() {
        "mp4" => ("[ext=mp4]", "[ext=m4a]"),
        "webm" => ("[ext=webm]", "[ext=webm]"),
        _ => ("", ""),
    };
    match height {
        Some(h) if vext.is_empty() => {
            format!("bv*[height<={h}]+ba/b[height<={h}]/bv*+ba/b")
        }
        Some(h) => {
            format!("bv*{vext}[height<={h}]+ba{aext}/bv*[height<={h}]+ba/b[height<={h}]/bv*+ba/b")
        }
        None if vext.is_empty() => "bv*+ba/b".into(),
        None => format!("bv*{vext}+ba{aext}/bv*+ba/b"),
    }
}

pub(crate) fn ytdlp_selection_args(opts: &MediaDownloadOptions, has_ffmpeg: bool) -> Vec<String> {
    let mut args = Vec::new();
    if opts.kind.eq_ignore_ascii_case("audio") {
        args.push("-f".into());
        args.push("ba/b".into());
        if has_ffmpeg {
            args.push("-x".into());
            args.push("--audio-format".into());
            args.push(sanitize_audio_format(&opts.audio_format));
            args.push("--audio-quality".into());
            args.push(sanitize_audio_quality(&opts.audio_quality));
        }
        return args;
    }
    args.push("-f".into());
    args.push(video_format_selector(opts, has_ffmpeg));
    if has_ffmpeg {
        match opts.container.as_str() {
            "mp4" | "mkv" | "webm" => {
                args.push("--merge-output-format".into());
                args.push(opts.container.clone());
            }
            _ => {}
        }
    }
    args
}

fn sanitize_audio_quality(value: &str) -> String {
    let v = value.trim().to_ascii_uppercase();
    if let Ok(n) = v.parse::<u8>() {
        if n <= 10 {
            return n.to_string();
        }
    }
    if let Some(kbps) = v.strip_suffix('K') {
        if let Ok(n) = kbps.parse::<u16>() {
            if (32..=512).contains(&n) {
                return format!("{n}K");
            }
        }
    }
    "0".into()
}

fn sanitize_sub_langs(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '*' | ',' | '-' | '_'))
        .collect();
    let parts: Vec<&str> = cleaned.split(',').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return "es.*,en.*".into();
    }
    if parts.iter().any(|p| p.eq_ignore_ascii_case("all")) {
        return "all".into();
    }
    parts.join(",")
}

/// Con `fallback` o `local` los subtítulos no se piden junto al vídeo: así un 429 de YouTube
/// nunca estropea la descarga del vídeo.
pub(super) fn wants_subs_with_video(opts: &MediaDownloadOptions) -> bool {
    opts.sub_source != "fallback" && opts.sub_source != "local"
}

/// Segunda pasada (`fallback`): solo subtítulos, aparte y tolerando fallos.
pub(super) fn ytdlp_subs_only_args(opts: &MediaDownloadOptions, has_ffmpeg: bool) -> Vec<String> {
    let mut args = vec![
        "--skip-download".into(),
        "--no-overwrites".into(),
        "--quiet".into(),
        "--no-progress".into(),
        "--sub-langs".into(),
        sanitize_sub_langs(&opts.sub_langs),
        "--write-subs".into(),
        "--sleep-subtitles".into(),
        "2".into(),
        "--ignore-errors".into(),
    ];
    if opts.auto_subs {
        args.push("--write-auto-subs".into());
    }
    if has_ffmpeg {
        // "En el vídeo" se mezcla después desde el .srt.
        let format = match opts.subtitles.trim().to_ascii_lowercase().as_str() {
            "vtt" => Some("vtt"),
            "ass" => Some("ass"),
            "lrc" => Some("lrc"),
            "original" => None,
            _ => Some("srt"),
        };
        if let Some(format) = format {
            args.push("--convert-subs".into());
            args.push(format.into());
        }
    }
    args
}

pub(super) fn ytdlp_subtitle_args(opts: &MediaDownloadOptions, has_ffmpeg: bool) -> Vec<String> {
    let mode = opts.subtitles.trim().to_ascii_lowercase();
    if mode == "none" || mode.is_empty() || !wants_subs_with_video(opts) {
        return Vec::new();
    }
    // El audio extraído no conserva un contenedor de vídeo: "en el vídeo" se guarda como .srt al lado.
    let mut args = vec![
        "--sub-langs".into(),
        sanitize_sub_langs(&opts.sub_langs),
        "--write-subs".into(),
        // `es.*` expande a varias pistas (es, es-orig, es-419…) y cada una es una
        // petición; en listas YouTube responde 429. Espaciamos las peticiones y
        // evitamos que un fallo de subtítulos descarte el vídeo entero.
        "--sleep-subtitles".into(),
        "2".into(),
        "--ignore-errors".into(),
    ];
    if opts.auto_subs {
        args.push("--write-auto-subs".into());
    }
    if !has_ffmpeg {
        return args;
    }
    let audio = opts.kind.eq_ignore_ascii_case("audio");
    match mode.as_str() {
        "embed" if !audio => args.push("--embed-subs".into()),
        "embed" => {
            args.push("--convert-subs".into());
            args.push("srt".into());
        }
        "srt" | "vtt" | "ass" | "lrc" => {
            args.push("--convert-subs".into());
            args.push(mode);
        }
        _ => {}
    }
    args
}

pub(super) fn ytdlp_extra_args(
    opts: &MediaDownloadOptions,
    has_ffmpeg: bool,
    sponsorblock: bool,
) -> Vec<String> {
    let mut args = Vec::new();
    if !has_ffmpeg {
        return args;
    }
    if opts.embed_chapters {
        args.push("--embed-chapters".into());
    }
    if opts.sponsorblock && sponsorblock {
        args.push("--sponsorblock-remove".into());
        args.push("sponsor,selfpromo,interaction".into());
    }
    args
}

pub(super) fn ytdlp_thumbnail_args(opts: &MediaDownloadOptions, has_ffmpeg: bool) -> Vec<String> {
    if !opts.embed_thumbnail {
        return Vec::new();
    }
    if has_ffmpeg {
        vec![
            "--embed-thumbnail".into(),
            "--convert-thumbnails".into(),
            "jpg".into(),
        ]
    } else {
        vec!["--write-thumbnail".into()]
    }
}

pub(crate) fn ytdlp_output_template(playlist: bool) -> &'static str {
    if playlist {
        "%(playlist_title|title).180B/%(playlist_index)s - %(title).180B [%(id)s].%(ext)s"
    } else {
        "%(title).180B/%(title).180B [%(id)s].%(ext)s"
    }
}

#[cfg(test)]
mod tests {
    use super::{video_format_selector, ytdlp_output_template, ytdlp_selection_args};
    use crate::downloads::model::MediaDownloadOptions;

    #[test]
    fn video_format_respects_height_and_container() {
        let opts = MediaDownloadOptions {
            quality: "1080".into(),
            container: "mp4".into(),
            ..Default::default()
        };
        let selector = video_format_selector(&opts, true);
        assert!(selector.contains("height<=1080"));
        assert!(selector.contains("ext=mp4"));
        let args = ytdlp_selection_args(&opts, true);
        assert!(args
            .windows(2)
            .any(|w| w[0] == "--merge-output-format" && w[1] == "mp4"));
    }

    #[test]
    fn audio_extract_uses_ffmpeg() {
        let opts = MediaDownloadOptions {
            kind: "audio".into(),
            audio_format: "flac".into(),
            ..Default::default()
        };
        let args = ytdlp_selection_args(&opts, true);
        assert!(args.contains(&"-x".into()));
        assert!(args
            .windows(2)
            .any(|w| w[0] == "--audio-format" && w[1] == "flac"));
        let no_ffmpeg = ytdlp_selection_args(&opts, false);
        assert!(!no_ffmpeg.contains(&"-x".into()));
    }

    #[test]
    fn subtitle_args_follow_options() {
        let opts = MediaDownloadOptions {
            subtitles: "vtt".into(),
            sub_langs: "es.*, en.*;rm -rf".into(),
            auto_subs: false,
            ..Default::default()
        };
        let args = super::ytdlp_subtitle_args(&opts, true);
        assert!(args
            .windows(2)
            .any(|w| w[0] == "--sub-langs" && w[1] == "es.*,en.*rm-rf"));
        assert!(!args.contains(&"--write-auto-subs".into()));
        assert!(args
            .windows(2)
            .any(|w| w[0] == "--convert-subs" && w[1] == "vtt"));

        let all = MediaDownloadOptions {
            subtitles: "embed".into(),
            sub_langs: "all".into(),
            ..Default::default()
        };
        let args = super::ytdlp_subtitle_args(&all, true);
        assert!(args
            .windows(2)
            .any(|w| w[0] == "--sub-langs" && w[1] == "all"));
        assert!(args.contains(&"--write-auto-subs".into()));
        assert!(args.contains(&"--embed-subs".into()));

        let audio = MediaDownloadOptions {
            kind: "audio".into(),
            subtitles: "srt".into(),
            ..Default::default()
        };
        let args = super::ytdlp_subtitle_args(&audio, true);
        assert!(args.contains(&"--write-subs".into()));
        assert!(args
            .windows(2)
            .any(|w| w[0] == "--convert-subs" && w[1] == "srt"));
        assert!(!args.contains(&"--embed-subs".into()));

        let audio_embed = MediaDownloadOptions {
            kind: "audio".into(),
            subtitles: "embed".into(),
            ..Default::default()
        };
        let args = super::ytdlp_subtitle_args(&audio_embed, true);
        assert!(!args.contains(&"--embed-subs".into()));
        assert!(args
            .windows(2)
            .any(|w| w[0] == "--convert-subs" && w[1] == "srt"));
    }

    #[test]
    fn audio_quality_is_sanitized() {
        assert_eq!(super::sanitize_audio_quality("320k"), "320K");
        assert_eq!(super::sanitize_audio_quality("5"), "5");
        assert_eq!(super::sanitize_audio_quality("99"), "0");
        assert_eq!(super::sanitize_audio_quality("--exec"), "0");
    }

    #[test]
    fn media_output_uses_title_folder() {
        assert!(ytdlp_output_template(false).starts_with("%(title).180B/"));
        assert!(ytdlp_output_template(true).starts_with("%(playlist_title|title).180B/"));
    }
}
