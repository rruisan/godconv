use crate::ocr::language::primary_subtag;

/// Corrige las confusiones típicas del OCR sobre subtítulos. Solo reglas que
/// casi nunca estropean texto correcto.
pub fn fix_ocr_text(text: &str, text_lang: Option<&str>) -> String {
    let primary = text_lang.map(primary_subtag).unwrap_or_default();
    text.lines()
        .map(|line| fix_ocr_line(line.trim(), &primary))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn fix_ocr_line(line: &str, primary: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let lower = |i: Option<usize>| {
        i.and_then(|i| chars.get(i))
            .is_some_and(|c| c.is_lowercase())
    };
    let boundary = |i: usize| chars.get(i).is_none_or(|c| !c.is_alphanumeric());
    let mut out = String::with_capacity(line.len());
    for (i, &c) in chars.iter().enumerate() {
        let prev = i.checked_sub(1);
        let fixed = match c {
            // "detaiL" → "detail"
            'L' if lower(prev) && lower(i.checked_sub(2)) && boundary(i + 1) => 'l',
            // "copperp/ate", "manchma/" → l
            '/' if lower(prev)
                && (lower(Some(i + 1)) || (boundary(i + 1) && chars.get(i + 1) != Some(&'/'))) =>
            {
                'l'
            }
            'õ' if matches!(primary, "de" | "sv" | "fi" | "tr" | "hu" | "is") => 'ö',
            _ => c,
        };
        out.push(fixed);
    }
    // El punto final se lee a menudo como guion: "chulas-" → "chulas."
    let mut tail = out.chars().rev();
    if tail.next() == Some('-') && tail.next().is_some_and(char::is_alphabetic) {
        out.pop();
        out.push('.');
    }
    if primary == "es" && out.contains('!') {
        let dash = out.len() - out.trim_start_matches(['-', ' ']).len();
        let mut rest = out[dash..].chars();
        if rest.next() == Some('i') && rest.next().is_some_and(char::is_uppercase) {
            out.replace_range(dash..dash + 1, "¡");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::fix_ocr_text;

    #[test]
    fn fixes_common_ocr_confusions() {
        assert_eq!(
            fix_ocr_text("Western detaiL Attention to detail.", Some("en")),
            "Western detail Attention to detail."
        );
        assert_eq!(
            fix_ocr_text("from a copperp/ate", Some("en")),
            "from a copperplate"
        );
        assert_eq!(
            fix_ocr_text("Nun, manchma/ machen", Some("de")),
            "Nun, manchmal machen"
        );
        assert_eq!(
            fix_ocr_text("ein schõnes Detail", Some("de")),
            "ein schönes Detail"
        );
        assert_eq!(
            fix_ocr_text("Son muy chulas-", Some("es")),
            "Son muy chulas."
        );
        assert_eq!(
            fix_ocr_text("- iMadre mía!\n- Hay que pasar", Some("es")),
            "- ¡Madre mía!\n- Hay que pasar"
        );
        assert_eq!(fix_ocr_text("1/2 de ALL", Some("en")), "1/2 de ALL");
        assert_eq!(fix_ocr_text("- Sí.\n-", Some("es")), "- Sí.\n-");
    }
}
