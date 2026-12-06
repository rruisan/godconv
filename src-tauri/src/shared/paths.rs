use std::path::{Component, Path, PathBuf};

const WINDOWS_RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

pub fn sanitize_folder_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
            if !out.ends_with('_') {
                out.push('_');
            }
        } else {
            out.push(ch);
        }
    }
    let mut out = out.trim().trim_matches('.').trim().to_string();
    while out.ends_with([' ', '.']) {
        out.pop();
    }
    out = out.trim().to_string();
    if out.is_empty() {
        out = "descarga".into();
    }
    let stem = out.split('.').next().unwrap_or(&out);
    if WINDOWS_RESERVED
        .iter()
        .any(|reserved| stem.eq_ignore_ascii_case(reserved))
    {
        out.push('_');
    }
    const MAX: usize = 120;
    if out.chars().count() > MAX {
        out = out.chars().take(MAX).collect();
        while out.ends_with([' ', '.']) {
            out.pop();
        }
        if out.is_empty() {
            out = "descarga".into();
        }
    }
    out
}

pub fn titled_dir(base: &Path, title: &str) -> PathBuf {
    base.join(sanitize_folder_name(title))
}

pub fn unique_file(dir: &Path, name: &str) -> PathBuf {
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("archivo");
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    let mut n = 0u32;
    loop {
        let file_name = if n == 0 {
            name.to_string()
        } else if ext.is_empty() {
            format!("{stem}-{n}")
        } else {
            format!("{stem}-{n}.{ext}")
        };
        let candidate = dir.join(file_name);
        if !candidate.exists() {
            return candidate;
        }
        n += 1;
        if n > 10_000 {
            let uuid = uuid::Uuid::new_v4();
            return if ext.is_empty() {
                dir.join(format!("{stem}-{uuid}"))
            } else {
                dir.join(format!("{stem}-{uuid}.{ext}"))
            };
        }
    }
}

pub fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub fn is_within(root: &Path, child: &Path) -> bool {
    let root = lexical_normalize(root);
    let child = lexical_normalize(child);
    let mut child_components = child.components();
    for expected in root.components() {
        match child_components.next() {
            Some(got) if got == expected => {}
            _ => return false,
        }
    }
    true
}

pub fn safe_join(root: &Path, entry_name: &str) -> Result<PathBuf, String> {
    let normalized = entry_name.replace('\\', "/");
    let trimmed = normalized.trim_start_matches('/');
    let entry = Path::new(trimmed);
    if entry.as_os_str().is_empty() {
        return Err(empty_name_err());
    }
    let mut out = root.to_path_buf();
    let mut depth = 0u32;
    for component in entry.components() {
        match component {
            Component::Normal(segment) => {
                let text = segment.to_string_lossy();
                if text.is_empty() || text == "." || text == ".." || text.contains(':') {
                    return Err(tr!(
                        "La ruta del archivo comprimido no es segura.",
                        "The path inside the archive is not safe."
                    ));
                }
                out.push(segment);
                depth += 1;
            }
            Component::CurDir => {}
            Component::ParentDir | Component::Prefix(_) | Component::RootDir => {
                return Err(slip_err());
            }
        }
    }
    if depth == 0 {
        return Err(empty_name_err());
    }
    if !is_within(root, &out) {
        return Err(slip_err());
    }
    Ok(out)
}

fn empty_name_err() -> String {
    tr!(
        "Nombre de archivo vacío en el archivo comprimido.",
        "Empty file name inside the archive."
    )
}

fn slip_err() -> String {
    tr!(
        "La ruta sale de la carpeta de destino (zip-slip).",
        "The path leaves the destination folder (zip-slip)."
    )
}

pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = from_hex(bytes[i + 1]);
            let lo = from_hex(bytes[i + 2]);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn from_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{is_within, percent_decode, safe_join, sanitize_folder_name};
    use std::path::Path;

    #[test]
    fn sanitizes_windows_names() {
        assert_eq!(sanitize_folder_name(r#"a<>:"/\|?*b"#), "a_b");
        assert_eq!(sanitize_folder_name("titulo...   "), "titulo");
        assert_eq!(sanitize_folder_name("CON"), "CON_");
        assert_eq!(sanitize_folder_name("   "), "descarga");
    }

    #[test]
    fn rejects_zip_slip() {
        let root = Path::new(r"C:\downloads\titulo");
        assert!(safe_join(root, "../secret.txt").is_err());
        assert!(safe_join(root, r"..\secret.txt").is_err());
        assert!(safe_join(root, r"C:\Windows\x.txt").is_err());
        let from_abs = safe_join(root, "/etc/passwd").unwrap();
        assert!(is_within(root, &from_abs));
        assert!(from_abs.ends_with("passwd"));
        let ok = safe_join(root, "folder/clip.mp4").unwrap();
        assert!(is_within(root, &ok));
        assert!(ok.ends_with("clip.mp4"));
    }

    #[test]
    fn decodes_magnet_dn() {
        assert_eq!(percent_decode("Mi%20Serie"), "Mi Serie");
        assert_eq!(percent_decode("a+b"), "a b");
    }
}
