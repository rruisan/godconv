use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::ocr;

/// Lo que Windows Update ofrece como paquete OCR: `(idioma BCP-47, capacidad, nombre)`.
pub(super) const PACKS: &[(&str, &str, &str)] = &[
    ("ar", "ar-SA", "Árabe"),
    ("bg", "bg-BG", "Búlgaro"),
    ("bs", "bs-LATN-BA", "Bosnio"),
    ("cs", "cs-CZ", "Checo"),
    ("da", "da-DK", "Danés"),
    ("de", "de-DE", "Alemán"),
    ("el", "el-GR", "Griego"),
    ("en", "en-US", "Inglés"),
    ("es", "es-ES", "Español"),
    ("fi", "fi-FI", "Finés"),
    ("fr", "fr-FR", "Francés"),
    ("hr", "hr-HR", "Croata"),
    ("hu", "hu-HU", "Húngaro"),
    ("it", "it-IT", "Italiano"),
    ("ja", "ja-JP", "Japonés"),
    ("ko", "ko-KR", "Coreano"),
    ("nb", "nb-NO", "Noruego"),
    ("nl", "nl-NL", "Neerlandés"),
    ("pl", "pl-PL", "Polaco"),
    ("pt", "pt-PT", "Portugués"),
    ("ro", "ro-RO", "Rumano"),
    ("ru", "ru-RU", "Ruso"),
    ("sk", "sk-SK", "Eslovaco"),
    ("sl", "sl-SI", "Esloveno"),
    ("sr-Latn", "sr-LATN-RS", "Serbio"),
    ("sv", "sv-SE", "Sueco"),
    ("tr", "tr-TR", "Turco"),
    ("zh-Hans", "zh-CN", "Chino"),
];

/// Idioma que se ofrece cuando el subtítulo no dice el suyo y no hay ningún OCR.
const FALLBACK_LANG: &str = "es";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub struct OcrPackOffer {
    pub capability: String,
    pub language: String,
    pub label: String,
}

fn pack_for(bcp47: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    let primary = bcp47.split('-').next().unwrap_or("").to_ascii_lowercase();
    PACKS
        .iter()
        .find(|(lang, _, _)| lang.eq_ignore_ascii_case(bcp47))
        .or_else(|| PACKS.iter().find(|(lang, _, _)| *lang == primary))
}

pub fn is_installable(bcp47: &str) -> bool {
    pack_for(bcp47).is_some()
}

/// Paquetes que harían falta para leer esos idiomas (`None` = pista sin idioma).
pub fn offers_for(langs: &[Option<String>], installed: &[String]) -> Vec<OcrPackOffer> {
    let mut out = BTreeSet::new();
    for lang in langs {
        let lang = match lang {
            Some(lang) => lang.as_str(),
            // Sin idioma declarado vale cualquier reconocedor latino ya instalado.
            None if installed.is_empty() => FALLBACK_LANG,
            None => continue,
        };
        if ocr::has_engine_for(lang, installed) {
            continue;
        }
        if let Some((language, capability, label)) = pack_for(lang) {
            out.insert(OcrPackOffer {
                capability: (*capability).into(),
                language: (*language).into(),
                label: (*label).into(),
            });
        }
    }
    out.into_iter().collect()
}

pub(super) fn label_of(cap: &str) -> String {
    PACKS
        .iter()
        .find(|(_, c, _)| c.eq_ignore_ascii_case(cap))
        .map(|(_, _, label)| (*label).to_string())
        .unwrap_or_else(|| cap.to_string())
}

#[cfg(test)]
mod tests {
    use super::offers_for;

    #[test]
    fn offers_only_missing_installable_packs() {
        let installed = vec!["es-ES".to_string()];
        let langs = vec![
            Some("en".to_string()),
            Some("es".to_string()),
            Some("hi".to_string()),
            Some("de".to_string()),
            Some("en".to_string()),
            None,
        ];
        let caps: Vec<String> = offers_for(&langs, &installed)
            .into_iter()
            .map(|o| o.capability)
            .collect();
        assert_eq!(caps, ["de-DE", "en-US"]);
        assert_eq!(offers_for(&[None], &[])[0].capability, "es-ES");
    }
}
