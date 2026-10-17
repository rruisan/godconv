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

pub(super) fn rar_err(err: impl std::fmt::Display) -> String {
    let msg = err.to_string();
    if looks_incomplete(&msg) {
        return "El archivo comprimido aún no está completo.".into();
    }
    if msg.to_ascii_lowercase().contains("password") || msg.to_ascii_lowercase().contains("encrypt")
    {
        return "El RAR está protegido con contraseña.".into();
    }
    format!("No se pudo extraer el RAR: {msg}")
}

fn looks_incomplete(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("next volume")
        || lower.contains("cannot find volume")
        || lower.contains("unexpected end")
        || lower.contains("unexpected eof")
        || lower.contains("truncated")
        || lower.contains("incomplete")
}

pub(super) fn io_err(err: io::Error) -> String {
    format!("Error de archivo: {err}")
}
