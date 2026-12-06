//! 7-Zip (`7z.exe` + `7z.dll`) como programa aparte: abre los RAR (RAR4, RAR5,
//! sólidos y multivolumen) y hace de respaldo para los 7z que `sevenz-rust2` no lee.
//!
//! Viaja como sidecar junto a la app; si falta (desarrollo sin `npm run fetch-tools`),
//! se usa el 7-Zip instalado. Antes de extraer se lista el contenido y se rechaza lo
//! inseguro (rutas que salen del destino, enlaces) o lo cifrado.

use crate::archives::errors::{io_err, links_err, password_err, slip_err, tool_err};
use crate::infra::ffmpeg::lower_priority;
use crate::infra::sidecar::resolve_bin_path;
use crate::shared::paths::{is_within, safe_join};
use std::ffi::OsString;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Contraseña de relleno: sin ella, 7-Zip pide una por consola ante un archivo cifrado
/// y se quedaría esperando. Con ella falla al momento con "Wrong password".
const NO_PASSWORD: &str = "-pgodconv-sin-clave";

pub(super) fn available() -> bool {
    find_7zip().is_some()
}

/// Extrae `archive` en `temp`. `kind` solo sirve para los mensajes ("RAR", "7z").
pub(super) fn extract(archive: &Path, temp: &Path, kind: &str) -> Result<(), String> {
    let seven = find_7zip().ok_or_else(|| {
        tr!(
            "Falta 7-Zip para abrir el {kind}. Ejecuta: npm run fetch-tools",
            "7-Zip is missing to open the {kind}. Run: npm run fetch-tools"
        )
    })?;
    // Sin `-ba`: así el listado incluye la cabecera del archivo, donde 7-Zip anota
    // errores como "Missing volume" (con `-ba` solo devuelve un código de error).
    let listing = run(&seven, &["l", "-slt"], archive, None).map_err(run_err)?;
    if !succeeded(&listing) {
        return Err(tool_err(kind, &combined(&listing)));
    }
    check_entries(
        &String::from_utf8_lossy(&listing.stdout),
        archive,
        temp,
        kind,
    )?;

    let extracted =
        run(&seven, &["x", "-y", "-bso0", "-bsp0"], archive, Some(temp)).map_err(run_err)?;
    if !succeeded(&extracted) {
        return Err(tool_err(kind, &combined(&extracted)));
    }
    if extracted.status.code() == Some(1) {
        tracing::warn!(
            archive = %archive.display(),
            "7-Zip terminó con avisos: {}",
            combined(&extracted).trim()
        );
    }
    verify_tree(temp, temp)
}

fn run_err(err: std::io::Error) -> String {
    tr!(
        "No se pudo ejecutar 7-Zip: {err}",
        "Could not run 7-Zip: {err}"
    )
}

fn find_7zip() -> Option<PathBuf> {
    if let Some(bundled) = resolve_bin_path("7z") {
        return Some(bundled);
    }
    if let Ok(path) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join("7z.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    [
        PathBuf::from(r"C:\Program Files\7-Zip\7z.exe"),
        PathBuf::from(r"C:\Program Files (x86)\7-Zip\7z.exe"),
    ]
    .into_iter()
    .find(|path| path.is_file())
}

fn run(
    seven: &Path,
    args: &[&str],
    archive: &Path,
    out_dir: Option<&Path>,
) -> std::io::Result<Output> {
    let mut cmd = Command::new(seven);
    cmd.args(args).arg("-sccUTF-8").arg(NO_PASSWORD);
    if let Some(dir) = out_dir {
        let mut flag = OsString::from("-o");
        flag.push(dir.as_os_str());
        cmd.arg(flag);
    }
    let child = cmd
        .arg("--")
        .arg(archive)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    lower_priority(child.id());
    child.wait_with_output()
}

/// 0 = bien, 1 = avisos que no impiden extraer (p. ej. datos tras el final del archivo).
fn succeeded(output: &Output) -> bool {
    matches!(output.status.code(), Some(0) | Some(1))
}

fn combined(output: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    )
}

#[derive(Default)]
struct Entry {
    path: String,
    encrypted: bool,
    link: bool,
}

/// Recorre el listado técnico (`l -slt`): tras la cabecera del archivo, una línea
/// `----------` y luego un bloque `Clave = valor` por entrada.
fn parse_listing(listing: &str) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut current: Option<Entry> = None;
    let body = listing
        .lines()
        .skip_while(|line| line.trim_end() != "----------")
        .skip(1);
    for line in body {
        let Some((key, value)) = line
            .split_once(" = ")
            .or_else(|| line.strip_suffix(" =").map(|key| (key, "")))
        else {
            continue;
        };
        if key == "Path" {
            entries.extend(current.take());
            current = Some(Entry {
                path: value.to_string(),
                ..Entry::default()
            });
            continue;
        }
        let Some(entry) = current.as_mut() else {
            continue;
        };
        match key {
            "Encrypted" => entry.encrypted |= value == "+",
            "Symbolic Link" | "Hard Link" => entry.link |= !value.is_empty(),
            "Attributes" => entry.link |= attributes_mark_link(value),
            _ => {}
        }
    }
    entries.extend(current);
    entries
}

/// `Attributes` trae los atributos de Windows (`L` = punto de reanálisis: enlace o
/// unión) y, si el archivo viene de Unix, el modo (`lrwxrwxrwx` = enlace simbólico).
fn attributes_mark_link(value: &str) -> bool {
    let mut parts = value.split_whitespace();
    let windows = parts.next().unwrap_or("");
    let windows_link = !windows.starts_with(['-', 'l', 'd']) && windows.contains('L');
    windows_link
        || value
            .split_whitespace()
            .any(|part| part.starts_with('l') && part.len() == 10)
}

fn check_entries(listing: &str, archive: &Path, temp: &Path, kind: &str) -> Result<(), String> {
    let archive_name = archive.file_name().and_then(|n| n.to_str()).unwrap_or("");
    for entry in parse_listing(listing) {
        if entry.path.is_empty() || entry.path == archive_name {
            continue;
        }
        if entry.encrypted {
            return Err(password_err(kind));
        }
        if entry.link {
            return Err(links_err(kind));
        }
        safe_join(temp, &entry.path)?;
    }
    Ok(())
}

/// Red de seguridad tras extraer: nada fuera de `root` y ningún enlace.
fn verify_tree(root: &Path, dir: &Path) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(io_err)? {
        let entry = entry.map_err(io_err)?;
        let path = entry.path();
        if !is_within(root, &path) {
            return Err(slip_err());
        }
        let meta = fs::symlink_metadata(&path).map_err(io_err)?;
        if meta.file_type().is_symlink() || is_reparse_point(&meta) {
            return Err(tr!(
                "El archivo contiene enlaces, se aborta por seguridad.",
                "The archive contains links; aborting for safety."
            ));
        }
        if meta.is_dir() {
            verify_tree(root, &path)?;
        }
    }
    Ok(())
}

fn is_reparse_point(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & crate::archives::FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_entries_from_technical_listing() {
        let listing = "Listing archive: C:\\pack.rar\n\n--\nPath = C:\\pack.rar\nType = Rar5\n\n----------\n\
                       Path = src\\a.txt\nFolder = -\nAttributes = A\nEncrypted = -\nSymbolic Link = \nHard Link = \n\n\
                       Path = src\\jn\nFolder = +\nAttributes = DL\nEncrypted = -\nSymbolic Link = /??/C:/x\n\n\
                       Path = src\\b.txt\nEncrypted = +\nAttributes =  -rw-r--r--\n";
        let entries = parse_listing(listing);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].path, "src\\a.txt");
        assert!(!entries[0].link && !entries[0].encrypted);
        assert!(entries[1].link);
        assert!(entries[2].encrypted && !entries[2].link);
    }

    #[test]
    fn spots_links_in_attributes() {
        assert!(attributes_mark_link("DL"));
        assert!(attributes_mark_link("AL"));
        assert!(attributes_mark_link(" lrwxrwxrwx"));
        assert!(attributes_mark_link("A lrwxrwxrwx"));
        assert!(!attributes_mark_link("A"));
        assert!(!attributes_mark_link("D drwxr-xr-x"));
        assert!(!attributes_mark_link(" -rw-r--r--"));
    }
}

#[cfg(test)]
pub(super) mod tests_support {
    pub(crate) fn bin() -> Option<std::path::PathBuf> {
        super::find_7zip()
    }
}
