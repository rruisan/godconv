use super::codecs::output_ext;
use super::naming::{slug, track_basename, unique_track_path};
use super::plan::{is_original, wants_mode, ExtractPlan};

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
    assert_eq!(
        names,
        ["Movie.eng.vtt", "Movie.eng.2.vtt", "Movie.eng.3.vtt"]
    );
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

#[test]
fn finished_outputs_are_reused_only_when_complete() {
    use super::files::finished_output;
    use super::job::{Step, TrackJob};

    let dir = std::env::temp_dir().join(format!("godconv-reuse-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let job = |name: &str, alt: Option<&str>, reusable: bool| TrackJob {
        track: track("audio", "aac", Some("spa"), None, 1),
        output: dir.join(name),
        tmp: dir.join(format!("{name}.godtmp")),
        args: Vec::new(),
        step: Step::Direct,
        fallback: alt.map(|alt| (dir.join(alt), dir.join(format!("{alt}.godtmp")), Vec::new())),
        encodes: false,
        reusable,
    };

    assert_eq!(finished_output(&job("a.m4a", None, true)), None);

    std::fs::write(dir.join("vacio.mp3"), b"").unwrap();
    assert_eq!(finished_output(&job("vacio.mp3", None, true)), None);

    std::fs::write(dir.join("b.mp3"), b"data").unwrap();
    assert_eq!(
        finished_output(&job("b.mp3", None, true)),
        Some(dir.join("b.mp3"))
    );
    // OCR aproximado: aunque exista, se rehace.
    assert_eq!(finished_output(&job("b.mp3", None, false)), None);

    // La copia directa cayó a .mka la otra vez.
    std::fs::write(dir.join("c.mka"), b"data").unwrap();
    assert_eq!(
        finished_output(&job("c.m4a", Some("c.mka"), true)),
        Some(dir.join("c.mka"))
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn max_quality_keeps_the_original_audio() {
    assert!(ExtractPlan::new("mp3", "srt", "original").keep_audio_as_is());
    assert!(ExtractPlan::new("original", "srt", "alta").keep_audio_as_is());
    assert!(!ExtractPlan::new("mp3", "srt", "alta").keep_audio_as_is());
    assert!(!ExtractPlan::new("mp3", "srt", "media").keep_audio_as_is());
}
