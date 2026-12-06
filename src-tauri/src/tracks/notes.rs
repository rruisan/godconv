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
            let engine = self
                .approx_engine
                .unwrap_or_else(|| tr!("otro idioma", "another language"));
            out.push(tr!(
                "OCR aproximado en {langs}: faltaba su paquete de reconocimiento y se usó {engine}. \
                 Instala el paquete OCR para un texto exacto.",
                "Approximate OCR in {langs}: its recognition pack was missing, so {engine} was used. \
                 Install the OCR pack for exact text."
            ));
        }
        if !self.no_pack.is_empty() {
            let langs = self.no_pack.into_iter().collect::<Vec<_>>().join(", ");
            out.push(tr!(
                "Subtítulos en {langs} guardados como imagen (.sup) porque falta su paquete OCR.",
                "Subtitles in {langs} saved as images (.sup) because their OCR pack is missing."
            ));
        }
        if !self.no_ocr.is_empty() {
            let langs = self.no_ocr.into_iter().collect::<Vec<_>>().join(", ");
            out.push(tr!(
                "Subtítulos en {langs} guardados como imagen (.sup): Windows no tiene OCR para ese idioma.",
                "Subtitles in {langs} saved as images (.sup): Windows has no OCR for that language."
            ));
        }
        out.extend(self.ocr_failed);
        out.extend(self.integrity);
        if self.vobsub > 0 {
            out.push(tr!(
                "{} subtítulos VobSub/DVB guardados como .mks: de ese formato de imagen no se saca texto.",
                "{} VobSub/DVB subtitles saved as .mks: text can't be extracted from that image format.",
                self.vobsub
            ));
        }
        if self.empty > 0 {
            out.push(tr!(
                "{} pistas de subtítulos venían vacías y se omitieron.",
                "{} subtitle tracks were empty and were skipped.",
                self.empty
            ));
        }
        let scope = |n: usize| {
            if videos <= 1 {
                tr!("El vídeo", "The video")
            } else {
                tr!("{n} de {videos} vídeos", "{n} of {videos} videos")
            }
        };
        // En inglés el verbo concuerda con el número de vídeos.
        let has = |n: usize| if videos <= 1 || n == 1 { "has" } else { "have" };
        if self.no_subs > 0 {
            let has = has(self.no_subs);
            out.push(tr!(
                "{} no trae subtítulos.",
                "{} {has} no subtitles.",
                scope(self.no_subs)
            ));
        }
        if self.no_audio > 0 {
            let has = has(self.no_audio);
            out.push(tr!(
                "{} no trae pistas de audio.",
                "{} {has} no audio tracks.",
                scope(self.no_audio)
            ));
        }
        if self.reused > 0 {
            let verb = if videos <= 1 { "tenía" } else { "tenían" };
            out.push(tr!(
                "{} ya {verb} pistas extraídas de antes y se reaprovecharon.",
                "{} already had tracks extracted earlier, and they were reused.",
                scope(self.reused)
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::Notes;

    #[test]
    fn messages_in_english() {
        crate::i18n::tests::english();
        let notes = Notes {
            no_subs: 2,
            no_audio: 1,
            empty: 3,
            ..Default::default()
        };
        assert_eq!(
            notes.into_messages(5),
            vec![
                "3 subtitle tracks were empty and were skipped.",
                "2 of 5 videos have no subtitles.",
                "1 of 5 videos has no audio tracks.",
            ]
        );
    }
}
