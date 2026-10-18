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

    /// «Original» o calidad «Máxima»: la pista se copia tal cual. Recodificar a un
    /// formato con pérdida no puede mejorarla, solo empeorarla y, a menudo, hacerla más pesada.
    pub fn keep_audio_as_is(&self) -> bool {
        self.audio_original() || self.audio_quality == "original"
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
