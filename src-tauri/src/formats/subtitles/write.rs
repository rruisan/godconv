use crate::formats::subtitles::Cue;

pub(super) fn write_srt(cues: &[Cue]) -> String {
    let mut out = String::from("\u{feff}");
    for (i, cue) in cues.iter().enumerate() {
        out.push_str(&(i + 1).to_string());
        out.push('\n');
        out.push_str(&format_srt_time(cue.start_ms));
        out.push_str(" --> ");
        out.push_str(&format_srt_time(cue.end_ms));
        out.push('\n');
        out.push_str(cue.text.trim_end());
        out.push_str("\n\n");
    }
    out
}

pub(super) fn write_vtt(cues: &[Cue]) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for cue in cues {
        out.push_str(&format_vtt_time(cue.start_ms));
        out.push_str(" --> ");
        out.push_str(&format_vtt_time(cue.end_ms));
        out.push('\n');
        out.push_str(cue.text.trim_end());
        out.push_str("\n\n");
    }
    out
}

pub(super) fn write_ass(cues: &[Cue], ssa: bool) -> String {
    let mut out = String::from("[Script Info]\nScriptType: v4.00");
    if !ssa {
        out.push('+');
    }
    out.push_str("\nPlayResX: 1920\nPlayResY: 1080\nWrapStyle: 0\n\n[V4");
    if !ssa {
        out.push_str("+ ");
    } else {
        out.push(' ');
    }
    out.push_str("Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n");
    out.push_str("Style: Default,Arial,48,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,2,0,2,60,60,40,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n");
    for cue in cues {
        let text = cue.text.replace('\n', "\\N").replace(',', "，");
        out.push_str(&format!(
            "Dialogue: 0,{},{},Default,,0,0,0,,{}\n",
            format_ass_time(cue.start_ms),
            format_ass_time(cue.end_ms),
            text
        ));
    }
    out
}

pub(super) fn write_microdvd(cues: &[Cue]) -> String {
    const FPS: f64 = 23.976;
    let mut out = String::new();
    for cue in cues {
        let start = ((cue.start_ms as f64 / 1000.0) * FPS).round() as i64;
        let end = ((cue.end_ms as f64 / 1000.0) * FPS).round() as i64;
        out.push_str(&format!(
            "{{{}}}{{{}}}{}\n",
            start,
            end,
            cue.text.replace('\n', "|")
        ));
    }
    out
}

pub(super) fn write_lrc(cues: &[Cue]) -> String {
    let mut out = String::from("[ti:GodConv]\n\n");
    for cue in cues {
        out.push_str(&format_lrc_time(cue.start_ms));
        out.push_str(&cue.text.replace('\n', " "));
        out.push('\n');
    }
    out
}

pub(super) fn write_sbv(cues: &[Cue]) -> String {
    let mut out = String::new();
    for cue in cues {
        out.push_str(&format_sbv_time(cue.start_ms));
        out.push(',');
        out.push_str(&format_sbv_time(cue.end_ms));
        out.push('\n');
        out.push_str(cue.text.trim_end());
        out.push_str("\n\n");
    }
    out
}

pub(super) fn write_ttml(cues: &[Cue]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<tt xmlns=\"http://www.w3.org/ns/ttml\" xml:lang=\"es\">\n  <body>\n    <div>\n",
    );
    for cue in cues {
        let text = cue
            .text
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('\n', "<br/>");
        out.push_str(&format!(
            "      <p begin=\"{}\" end=\"{}\">{}</p>\n",
            format_ttml_time(cue.start_ms),
            format_ttml_time(cue.end_ms),
            text
        ));
    }
    out.push_str("    </div>\n  </body>\n</tt>\n");
    out
}

pub(super) fn write_txt(cues: &[Cue]) -> String {
    let mut out = String::new();
    for cue in cues {
        out.push_str(&format_srt_time(cue.start_ms));
        out.push_str(" --> ");
        out.push_str(&format_srt_time(cue.end_ms));
        out.push('\n');
        out.push_str(cue.text.trim_end());
        out.push_str("\n\n");
    }
    out
}

fn hms_ms(ms: i64) -> (i64, i64, i64, i64) {
    let ms = ms.max(0);
    let h = ms / 3_600_000;
    let m = (ms % 3_600_000) / 60_000;
    let s = (ms % 60_000) / 1000;
    let milli = ms % 1000;
    (h, m, s, milli)
}

fn format_srt_time(ms: i64) -> String {
    let (h, m, s, milli) = hms_ms(ms);
    format!("{h:02}:{m:02}:{s:02},{milli:03}")
}

fn format_vtt_time(ms: i64) -> String {
    let (h, m, s, milli) = hms_ms(ms);
    format!("{h:02}:{m:02}:{s:02}.{milli:03}")
}

fn format_ass_time(ms: i64) -> String {
    let (h, m, s, milli) = hms_ms(ms);
    format!("{h}:{m:02}:{s:02}.{:02}", milli / 10)
}

fn format_lrc_time(ms: i64) -> String {
    let (h, m, s, milli) = hms_ms(ms);
    format!("[{:02}:{:02}.{:02}]", h * 60 + m, s, milli / 10)
}

fn format_sbv_time(ms: i64) -> String {
    let (h, m, s, milli) = hms_ms(ms);
    format!("{h}:{m:02}:{s:02}.{milli:03}")
}

fn format_ttml_time(ms: i64) -> String {
    format_vtt_time(ms)
}
