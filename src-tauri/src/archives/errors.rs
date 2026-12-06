use std::io;

const INCOMPLETE_ES: &str = "El archivo comprimido aún no está completo.";
const INCOMPLETE_EN: &str = "The archive is not complete yet.";

/// Mensaje de comprimido incompleto (faltan volúmenes o aún se está descargando).
pub(super) fn incomplete() -> String {
    if crate::i18n::is_english() {
        INCOMPLETE_EN.into()
    } else {
        INCOMPLETE_ES.into()
    }
}

/// Si `err` dice que el comprimido aún no está completo (y conviene reintentar más
/// tarde), sea cual sea el idioma en que se generó.
pub fn is_incomplete(err: &str) -> bool {
    err == INCOMPLETE_ES || err == INCOMPLETE_EN
}

/// Si el lector de 7z falló por algo que no sea un archivo incompleto o cifrado, es
/// decir, porque no entiende el formato y vale la pena probar con 7-Zip.
pub(super) fn sevenz_unreadable(msg: &str) -> bool {
    !looks_incomplete(msg) && !sevenz_encrypted(msg)
}

fn sevenz_encrypted(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("password") || lower.contains("encrypt")
}

pub(super) fn sevenz_err(msg: &str) -> String {
    if looks_incomplete(msg) {
        return incomplete();
    }
    if sevenz_encrypted(msg) {
        return tr!(
            "El 7z está protegido con contraseña.",
            "The 7z is password-protected."
        );
    }
    tr!(
        "No se pudo extraer el 7z: {msg}",
        "Could not extract the 7z: {msg}"
    )
}

/// Traduce la salida de 7-Zip (stderr + stdout) a un mensaje para el usuario.
pub(super) fn tool_err(kind: &str, output: &str) -> String {
    if looks_incomplete(output) {
        return incomplete();
    }
    let lower = output.to_ascii_lowercase();
    if lower.contains("wrong password") || lower.contains("encrypted archive") {
        return password_err(kind);
    }
    let detail = tool_error_lines(output);
    if detail.is_empty() {
        return tr!(
            "No se pudo extraer el {kind}.",
            "Could not extract the {kind}."
        );
    }
    let detail = detail.join("; ");
    tr!(
        "No se pudo extraer el {kind}: {detail}",
        "Could not extract the {kind}: {detail}"
    )
}

pub(super) fn password_err(kind: &str) -> String {
    tr!(
        "El {kind} está protegido con contraseña.",
        "The {kind} is password-protected."
    )
}

pub(super) fn links_err(kind: &str) -> String {
    tr!(
        "El {kind} contiene enlaces, se aborta por seguridad.",
        "The {kind} contains links; aborting for safety."
    )
}

pub(super) fn slip_err() -> String {
    tr!(
        "La ruta sale de la carpeta de destino (zip-slip).",
        "The path leaves the destination folder (zip-slip)."
    )
}
/// Las líneas de error de 7-Zip: `ERROR: …`, `ERROR = …` (cabecera del listado) y las
/// que siguen a `ERRORS:`. Como mucho tres, sin repetir.
fn tool_error_lines(output: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut in_block = false;
    for line in output.lines().map(str::trim) {
        if line == "ERRORS:" {
            in_block = true;
            continue;
        }
        let picked = line
            .strip_prefix("ERROR: ")
            .or_else(|| line.strip_prefix("ERROR = "))
            .or_else(|| (in_block && !line.is_empty()).then_some(line));
        if line.is_empty() {
            in_block = false;
        }
        if let Some(text) = picked {
            if !lines.contains(&text) {
                lines.push(text);
            }
        }
        if lines.len() == 3 {
            break;
        }
    }
    lines
}

pub(super) fn looks_incomplete(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("next volume")
        || lower.contains("cannot find volume")
        || lower.contains("missing volume")
        || lower.contains("unexpected end")
        || lower.contains("unexpected eof")
        || lower.contains("truncated")
        || lower.contains("incomplete")
}

pub(super) fn io_err(err: io::Error) -> String {
    tr!("Error de archivo: {err}", "File error: {err}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_7zip_errors() {
        let missing = "Listing archive: a.part1.rar\n--\nPath = a.part1.rar\nERROR = Missing volume : a.part3.rar\n";
        assert!(tool_err("RAR", missing).contains("aún no está completo"));
        let pass = "ERROR: Wrong password : a.txt\n";
        assert_eq!(
            tool_err("RAR", pass),
            "El RAR está protegido con contraseña."
        );
        let crc = "\nERRORS:\nCRC Failed : a.txt\n\nERROR: Data Error : b.txt\nERROR: Data Error : b.txt\n";
        assert_eq!(
            tool_err("RAR", crc),
            "No se pudo extraer el RAR: CRC Failed : a.txt; Data Error : b.txt"
        );
        assert_eq!(
            tool_err("RAR", "Created = \n"),
            "No se pudo extraer el RAR."
        );
        assert!(is_incomplete(&tool_err("RAR", missing)));
    }

    #[test]
    fn reads_7zip_errors_in_english() {
        crate::i18n::tests::english();
        let missing = "ERROR = Missing volume : a.part3.rar\n";
        let err = tool_err("RAR", missing);
        assert_eq!(err, "The archive is not complete yet.");
        assert!(is_incomplete(&err));
        assert_eq!(
            tool_err("RAR", "ERROR: Wrong password : a.txt\n"),
            "The RAR is password-protected."
        );
        assert_eq!(
            tool_err("RAR", "ERROR: Data Error : b.txt\n"),
            "Could not extract the RAR: Data Error : b.txt"
        );
        assert!(!is_incomplete("Could not extract the RAR."));
    }

    #[test]
    fn only_unreadable_7z_goes_to_7zip() {
        assert!(sevenz_unreadable("Unsupported compression method"));
        assert!(!sevenz_unreadable("Password required"));
        assert!(!sevenz_unreadable("unexpected EOF"));
    }
}
