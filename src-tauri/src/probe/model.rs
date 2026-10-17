use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub format_name: String,
    pub duration_ms: Option<i64>,
    pub warning: Option<String>,
    pub has_audio: bool,
    pub has_text_subs: bool,
    pub has_bitmap_subs: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackInfo {
    pub index: u32,
    pub kind: String,
    pub codec: String,
    pub language: Option<String>,
    pub title: Option<String>,
    pub channels: Option<u32>,
    pub is_bitmap: bool,
    pub forced: bool,
    pub hearing_impaired: bool,
}

#[derive(Debug, Clone)]
pub struct ProbedTracks {
    pub tracks: Vec<TrackInfo>,
    pub duration_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MediaStreamInfo {
    pub index: u32,
    pub kind: String,
    pub codec: String,
    pub profile: Option<String>,
    pub language: Option<String>,
    pub title: Option<String>,
    pub channels: Option<u32>,
    pub channel_layout: Option<String>,
    pub sample_rate: Option<u32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub bit_rate: Option<u64>,
    pub frame_rate: Option<String>,
    pub attached_pic: bool,
}
