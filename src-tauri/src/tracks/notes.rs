use std::collections::BTreeSet;

/// Avisos que no son errores; se agregan entre vídeos para no repetirlos por episodio.
#[derive(Default)]
pub(super) struct Notes {
    pub(super) approx: BTreeSet<String>,
    pub(super) approx_engine: Option<String>,
    /// Idiomas (BCP-47) que no se leyeron con su propio paquete OCR.
    pub(super) ocr_wanted: BTreeSet<String>,
    /// Sin paquete OCR, pero Windows lo ofrece.
    pub(super) no_pack: BTreeSet<String>,
    /// Sin paquete OCR y Windows no tiene ninguno para ese idioma.
    pub(super) no_ocr: BTreeSet<String>,
    pub(super) ocr_failed: Vec<String>,
    pub(super) vobsub: usize,
    pub(super) empty: usize,
    pub(super) no_subs: usize,
    pub(super) no_audio: usize,
    /// Vídeos con pistas ya extraídas en una tanda anterior que se reaprovecharon.
    pub(super) reused: usize,
    /// Pistas extraídas que no pasaron la verificación de integridad.
    pub(super) integrity: Vec<String>,
}

impl Notes {
    pub(super) fn into_messages(self, videos: usize) -> Vec<String> {
        let mut out = Vec::new();
        if !self.approx.is_empty() {
            let langs = self.approx.into_iter().collect::<Vec<_>>().join(", ");
            let engine = self.approx_engine.unwrap_or_else(|| "otro idioma".into());
            out.push(format!(
                "OCR aproximado en {langs}: faltaba su paquete de reconocimiento y se usó {engine}. \
                 Instala el paquete OCR para un texto exacto."
            ));
        }
        if !self.no_pack.is_empty() {
            let langs = self.no_pack.into_iter().collect::<Vec<_>>().join(", ");
            out.push(format!(
                "Subtítulos en {langs} guardados como imagen (.sup) porque falta su paquete OCR."
            ));
        }
        if !self.no_ocr.is_empty() {
            let langs = self.no_ocr.into_iter().collect::<Vec<_>>().join(", ");
            out.push(format!(
                "Subtítulos en {langs} guardados como imagen (.sup): Windows no tiene OCR para ese idioma."
            ));
        }
        out.extend(self.ocr_failed);
        out.extend(self.integrity);
        if self.vobsub > 0 {
            out.push(format!(
                "{} subtítulos VobSub/DVB guardados como .mks: de ese formato de imagen no se saca texto.",
                self.vobsub
            ));
        }
        if self.empty > 0 {
            out.push(format!(
                "{} pistas de subtítulos venían vacías y se omitieron.",
                self.empty
            ));
        }
        let scope = |n: usize| {
            if videos <= 1 {
                "El vídeo".to_string()
            } else {
                format!("{n} de {videos} vídeos")
            }
        };
        if self.no_subs > 0 {
            out.push(format!("{} no trae subtítulos.", scope(self.no_subs)));
        }
        if self.no_audio > 0 {
            out.push(format!("{} no trae pistas de audio.", scope(self.no_audio)));
        }
        if self.reused > 0 {
            let verb = if videos <= 1 { "tenía" } else { "tenían" };
            out.push(format!(
                "{} ya {verb} pistas extraídas de antes y se reaprovecharon.",
                scope(self.reused)
            ));
        }
        out
    }
}
