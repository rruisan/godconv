use std::io;

pub(super) fn sevenz_err(msg: &str) -> String {
    if looks_incomplete(msg) {
        return "El archivo comprimido aún no está completo.".into();
    }
    if msg.to_ascii_lowercase().contains("password") || msg.to_ascii_lowercase().contains("encrypt")
    {
        return "El 7z está protegido con contraseña.".into();
    }
    format!("No se pudo extraer el 7z: {msg}")
}

/// Traduce la salida de 7-Zip (stderr + stdout) a un mensaje para el usuario.
pub(super) fn tool_err(kind: &str, output: &str) -> String {
    if looks_incomplete(output) {
        return "El archivo comprimido aún no está completo.".into();
    }
    let lower = output.to_ascii_lowercase();
    if lower.contains("wrong password") || lower.contains("encrypted archive") {
        return format!("El {kind} está protegido con contraseña.");
    }
    let detail = tool_error_lines(output);
    if detail.is_empty() {
        return format!("No se pudo extraer el {kind}.");
    }
    format!("No se pudo extraer el {kind}: {}", detail.join("; "))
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
    format!("Error de archivo: {err}")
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
    }
}
