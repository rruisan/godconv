//! Elección del reconocedor OCR según el idioma del subtítulo.

/// Reconocedor elegido para una pista. `tag` vacío = idiomas del perfil de Windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OcrLanguage {
    Exact {
        tag: String,
    },
    /// No hay paquete OCR del idioma pedido; se usa otro del mismo alfabeto.
    Approx {
        tag: String,
        wanted: String,
    },
    /// Ningún reconocedor instalado sirve para ese alfabeto.
    Missing {
        wanted: String,
    },
}

impl OcrLanguage {
    pub fn engine_tag(&self) -> Option<&str> {
        match self {
            Self::Exact { tag } | Self::Approx { tag, .. } => Some(tag),
            Self::Missing { .. } => None,
        }
    }
}

/// ISO 639-1/639-2 (lo que traen los MKV) → etiqueta BCP-47 de Windows.
pub fn bcp47_for_iso(code: &str) -> Option<&'static str> {
    let code = code.trim().to_ascii_lowercase();
    let primary = code.split(['-', '_']).next().unwrap_or("");
    Some(match primary {
        "en" | "eng" => "en",
        "es" | "spa" => "es",
        "fr" | "fre" | "fra" => "fr",
        "de" | "ger" | "deu" => "de",
        "it" | "ita" => "it",
        "pt" | "por" | "pob" => "pt",
        "nl" | "dut" | "nld" => "nl",
        "da" | "dan" => "da",
        "nb" | "nn" | "no" | "nor" | "nob" | "nno" => "nb",
        "sv" | "swe" => "sv",
        "fi" | "fin" => "fi",
        "pl" | "pol" => "pl",
        "cs" | "cze" | "ces" => "cs",
        "sk" | "slo" | "slk" => "sk",
        "sl" | "slv" => "sl",
        "hr" | "hrv" => "hr",
        "bs" | "bos" => "bs",
        "sr" | "srp" => "sr-Latn",
        "ro" | "rum" | "ron" => "ro",
        "hu" | "hun" => "hu",
        "tr" | "tur" => "tr",
        "ca" | "cat" => "ca",
        "eu" | "baq" | "eus" => "eu",
        "gl" | "glg" => "gl",
        "et" | "est" => "et",
        "lv" | "lav" => "lv",
        "lt" | "lit" => "lt",
        "is" | "ice" | "isl" => "is",
        "id" | "ind" => "id",
        "ms" | "may" | "msa" => "ms",
        "vi" | "vie" => "vi",
        "el" | "gre" | "ell" => "el",
        "ru" | "rus" => "ru",
        "uk" | "ukr" => "uk",
        "bg" | "bul" => "bg",
        "ar" | "ara" => "ar",
        "he" | "heb" => "he",
        "fa" | "per" | "fas" => "fa",
        "hi" | "hin" => "hi",
        "th" | "tha" => "th",
        "ja" | "jpn" => "ja",
        "ko" | "kor" => "ko",
        "zh" | "chi" | "zho" => "zh-Hans",
        _ => return None,
    })
}

fn is_latin_script(tag: &str) -> bool {
    let primary = tag.split('-').next().unwrap_or("").to_ascii_lowercase();
    if primary == "sr" {
        return !tag.to_ascii_lowercase().contains("cyrl");
    }
    matches!(
        primary.as_str(),
        "en" | "es"
            | "fr"
            | "de"
            | "it"
            | "pt"
            | "nl"
            | "da"
            | "nb"
            | "nn"
            | "no"
            | "sv"
            | "fi"
            | "pl"
            | "cs"
            | "sk"
            | "sl"
            | "hr"
            | "bs"
            | "ro"
            | "hu"
            | "tr"
            | "ca"
            | "eu"
            | "gl"
            | "et"
            | "lv"
            | "lt"
            | "is"
            | "id"
            | "ms"
            | "vi"
    )
}

pub(super) fn primary_subtag(tag: &str) -> String {
    tag.split('-').next().unwrap_or("").to_ascii_lowercase()
}

/// Elige el reconocedor para una pista cuyo idioma es `iso` (o desconocido).
pub fn resolve_language(iso: Option<&str>, installed: &[String]) -> OcrLanguage {
    let wanted = iso.and_then(bcp47_for_iso);
    pick_language(wanted, installed)
}

/// ¿Hay un reconocedor instalado del mismo idioma que `bcp47`?
pub fn has_engine_for(bcp47: &str, installed: &[String]) -> bool {
    let primary = primary_subtag(bcp47);
    installed.iter().any(|tag| primary_subtag(tag) == primary)
}

fn pick_language(wanted: Option<&str>, installed: &[String]) -> OcrLanguage {
    if let Some(wanted) = wanted {
        let primary = primary_subtag(wanted);
        if let Some(tag) = installed.iter().find(|tag| primary_subtag(tag) == primary) {
            return OcrLanguage::Exact { tag: tag.clone() };
        }
        if !is_latin_script(wanted) {
            return OcrLanguage::Missing {
                wanted: wanted.to_string(),
            };
        }
    }
    let latin = ["es", "en"]
        .iter()
        .find_map(|want| installed.iter().find(|tag| primary_subtag(tag) == *want))
        .or_else(|| installed.iter().find(|tag| is_latin_script(tag)));
    match (wanted, latin) {
        (Some(wanted), Some(tag)) => OcrLanguage::Approx {
            tag: tag.clone(),
            wanted: wanted.to_string(),
        },
        (None, Some(tag)) => OcrLanguage::Exact { tag: tag.clone() },
        // Sin idioma conocido y sin reconocedor latino: el del perfil de Windows.
        (None, None) if !installed.is_empty() => OcrLanguage::Exact { tag: String::new() },
        (wanted, None) => OcrLanguage::Missing {
            wanted: wanted.unwrap_or("und").to_string(),
        },
    }
}

/// Idioma deducido del nombre del archivo (`peli.spa.sup`, `[eng]`, …).
pub fn language_from_hint(hint: &str) -> Option<&'static str> {
    let hint = hint.to_ascii_lowercase();
    if hint.contains("[spa]")
        || hint.contains("_spa")
        || hint.contains(".es.")
        || hint.contains(".spa.")
        || hint.contains("spanish")
    {
        return Some("spa");
    }
    if hint.contains("[eng]")
        || hint.contains("_eng")
        || hint.contains(".en.")
        || hint.contains(".eng.")
        || hint.contains("english")
    {
        return Some("eng");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{bcp47_for_iso, pick_language, OcrLanguage};

    fn installed(tags: &[&str]) -> Vec<String> {
        tags.iter().map(|t| t.to_string()).collect()
    }

    #[test]
    fn maps_mkv_language_codes() {
        assert_eq!(bcp47_for_iso("ger"), Some("de"));
        assert_eq!(bcp47_for_iso("deu"), Some("de"));
        assert_eq!(bcp47_for_iso("nob"), Some("nb"));
        assert_eq!(bcp47_for_iso("pt-BR"), Some("pt"));
        assert_eq!(bcp47_for_iso("und"), None);
    }

    #[test]
    fn picks_exact_then_same_script_then_gives_up() {
        let only_es = installed(&["es-ES"]);
        assert_eq!(
            pick_language(Some("es"), &only_es),
            OcrLanguage::Exact {
                tag: "es-ES".into()
            }
        );
        assert_eq!(
            pick_language(Some("en"), &only_es),
            OcrLanguage::Approx {
                tag: "es-ES".into(),
                wanted: "en".into()
            }
        );
        assert_eq!(
            pick_language(Some("ar"), &only_es),
            OcrLanguage::Missing {
                wanted: "ar".into()
            }
        );
        assert_eq!(
            pick_language(None, &only_es),
            OcrLanguage::Exact {
                tag: "es-ES".into()
            }
        );
        assert_eq!(
            pick_language(Some("en"), &installed(&["ru-RU"])),
            OcrLanguage::Missing {
                wanted: "en".into()
            }
        );
        assert_eq!(
            pick_language(Some("ru"), &installed(&["es-ES", "ru-RU"])),
            OcrLanguage::Exact {
                tag: "ru-RU".into()
            }
        );
    }
}
