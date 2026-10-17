//! Registro persistente de las extracciones de pistas de cada torrent.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::downloads::completion::download_fully_complete;
use crate::downloads::config::OCR_DECLINED_FILE;
use crate::downloads::hub::DownloadHub;
use crate::downloads::model::{
    de_extract_mode, default_extract_quality, extract_none, DownloadItem,
};
use crate::ocr::packs::OcrPackOffer;
use crate::tracks;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TorrentExtractRecord {
    pub info_hash: String,
    #[serde(default = "extract_none", deserialize_with = "de_extract_mode")]
    pub extract_audio: String,
    #[serde(default = "extract_none", deserialize_with = "de_extract_mode")]
    pub extract_subtitles: String,
    #[serde(default = "default_extract_quality")]
    pub extract_audio_quality: String,
    #[serde(default = "default_extract_status")]
    pub status: String,
    pub error: Option<String>,
    #[serde(default)]
    pub extracted_files: Vec<String>,
    #[serde(default)]
    pub notes: Vec<String>,
    /// Paquetes OCR que faltan; el trabajo espera (`needs_ocr`) a que el usuario decida.
    #[serde(default)]
    pub ocr_offer: Vec<OcrPackOffer>,
    /// Paquetes que habrían dado texto exacto en la última extracción.
    #[serde(default)]
    pub ocr_suggest: Vec<OcrPackOffer>,
    /// Solo existe mientras hay un trabajo vivo; no se persiste.
    #[serde(skip)]
    pub control: Option<tracks::ExtractControl>,
}

fn default_extract_status() -> String {
    "pending".into()
}

impl DownloadHub {
    fn ocr_declined_path(&self) -> Option<PathBuf> {
        (!self.extract_path.as_os_str().is_empty())
            .then(|| self.extract_path.with_file_name(OCR_DECLINED_FILE))
    }

    fn load_ocr_declined(&mut self) {
        let Some(path) = self.ocr_declined_path() else {
            return;
        };
        if let Ok(raw) = std::fs::read_to_string(path) {
            if let Ok(list) = serde_json::from_str::<Vec<String>>(&raw) {
                self.ocr_declined = list.into_iter().collect();
            }
        }
    }

    pub(crate) fn save_ocr_declined(&self) {
        let Some(path) = self.ocr_declined_path() else {
            return;
        };
        let mut list: Vec<&String> = self.ocr_declined.iter().collect();
        list.sort();
        if let Ok(json) = serde_json::to_string_pretty(&list) {
            let _ = std::fs::write(path, json);
        }
    }

    /// Los trabajos que esperaban la decisión sobre el OCR vuelven a la cola.
    pub(crate) fn release_ocr_waits(&mut self) -> bool {
        let mut any = false;
        for rec in self.extracts.values_mut() {
            if rec.status == "needs_ocr" {
                rec.status = "pending".into();
                rec.ocr_offer.clear();
                any = true;
            }
        }
        if any {
            self.save_extracts();
        }
        any
    }

    pub(crate) fn load_extracts(&mut self) {
        let Ok(raw) = std::fs::read_to_string(&self.extract_path) else {
            return;
        };
        if let Ok(map) = serde_json::from_str::<HashMap<String, TorrentExtractRecord>>(&raw) {
            self.extracts = map;
        } else if let Ok(list) = serde_json::from_str::<Vec<TorrentExtractRecord>>(&raw) {
            self.extracts = list
                .into_iter()
                .map(|rec| (rec.info_hash.clone(), rec))
                .collect();
        }
        for rec in self.extracts.values_mut() {
            if rec.status == "extracting" || rec.status == "needs_ocr" {
                rec.status = "pending".into();
                rec.ocr_offer.clear();
            }
        }
        self.load_ocr_declined();
    }

    pub(super) fn save_extracts(&self) {
        if self.extract_path.as_os_str().is_empty() {
            return;
        }
        if let Some(parent) = self.extract_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let Ok(json) = serde_json::to_string_pretty(&self.extracts) else {
            return;
        };
        let _ = std::fs::write(&self.extract_path, json);
    }

    /// `false` si ya hay una extracción en marcha para ese torrent.
    pub(crate) fn remember_extract(
        &mut self,
        hash: &str,
        extract_audio: &str,
        extract_subtitles: &str,
        audio_quality: &str,
    ) -> bool {
        let hash = hash.trim();
        let audio = tracks::normalize_mode(extract_audio);
        let subs = tracks::normalize_mode(extract_subtitles);
        if hash.is_empty() || (!tracks::wants_mode(&audio) && !tracks::wants_mode(&subs)) {
            return true;
        }
        if let Some(rec) = self.extracts.get_mut(hash) {
            if rec.status == "extracting" {
                match rec.control.as_ref() {
                    // Trabajando de verdad: no se pisa.
                    Some(ctl) if ctl.is_active() => return false,
                    // Solo esperaba turno: la nueva petición lo sustituye.
                    Some(ctl) => ctl.cancel(),
                    None => {}
                }
                rec.control = None;
            }
        }
        let quality = {
            let q = audio_quality.trim().to_ascii_lowercase();
            if q == "media" || q == "original" {
                q
            } else {
                "alta".into()
            }
        };
        let rec = self
            .extracts
            .entry(hash.to_string())
            .or_insert_with(|| TorrentExtractRecord {
                info_hash: hash.to_string(),
                extract_audio: audio.clone(),
                extract_subtitles: subs.clone(),
                extract_audio_quality: quality.clone(),
                status: "pending".into(),
                error: None,
                extracted_files: Vec::new(),
                notes: Vec::new(),
                ocr_offer: Vec::new(),
                ocr_suggest: Vec::new(),
                control: None,
            });
        rec.info_hash = hash.to_string();
        rec.extract_audio = audio;
        rec.extract_subtitles = subs;
        rec.extract_audio_quality = quality;
        rec.status = "pending".into();
        rec.error = None;
        rec.notes.clear();
        rec.ocr_offer.clear();
        rec.ocr_suggest.clear();
        self.save_extracts();
        true
    }

    pub(crate) fn forget_extract(&mut self, hash: &str) {
        if self.extracts.remove(hash).is_some() {
            self.save_extracts();
        }
    }

    pub(super) fn extract_control(&self, hash: &str) -> Option<tracks::ExtractControl> {
        self.extracts.get(hash).and_then(|rec| rec.control.clone())
    }
}

pub(crate) fn apply_extract(
    item: &mut DownloadItem,
    extracts: &HashMap<String, TorrentExtractRecord>,
) {
    let Some(rec) = extracts.get(&item.info_hash) else {
        return;
    };
    item.extract_audio = rec.extract_audio.clone();
    item.extract_subtitles = rec.extract_subtitles.clone();
    item.extract_audio_quality = rec.extract_audio_quality.clone();
    item.extracted_files = rec.extracted_files.clone();
    item.extract_notes = rec.notes.clone();
    item.extract_ocr_offer = rec.ocr_offer.clone();
    item.extract_ocr_suggest = rec.ocr_suggest.clone();
    if !download_fully_complete(item) && rec.status != "done" && rec.status != "extracting" {
        item.extract_status = Some("pending".into());
        item.extract_error = None;
        return;
    }
    item.extract_status = Some(rec.status.clone());
    item.extract_error = rec.error.clone();
    item.extract_stage = if rec.status == "extracting" {
        rec.control.as_ref().and_then(|ctl| ctl.stage())
    } else {
        None
    };
    if rec.status == "extracting" {
        if let Some((current, total)) = rec.control.as_ref().and_then(|ctl| ctl.videos()) {
            item.extract_video = Some(current);
            item.extract_videos = Some(total);
        }
        item.extract_step_percent = rec.control.as_ref().and_then(|ctl| ctl.step_percent());
    }
}
