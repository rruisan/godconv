//! 7z con `sevenz-rust2` y, como respaldo para RAR, el 7-Zip instalado.

use crate::archives::errors::{io_err, sevenz_err};
use crate::archives::FILE_ATTRIBUTE_REPARSE_POINT;
use crate::shared::paths::{is_within, safe_join};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) fn extract_7z(archive: &Path, temp: &Path) -> Result<(), String> {
    let mut reader = sevenz_rust2::ArchiveReader::open(archive, sevenz_rust2::Password::empty())
        .map_err(|e| sevenz_err(&e.to_string()))?;
    let mut fail = None;
    let walked = reader.for_each_entries(|entry, input| {
        if fail.is_some() {
            return Ok(false);
        }
        match extract_7z_entry(entry, input, temp) {
            Ok(()) => Ok(true),
            Err(err) => {
                fail = Some(err);
                Ok(false)
            }
        }
    });
    if let Some(err) = fail {
        return Err(err);
    }
    walked.map_err(|e| sevenz_err(&e.to_string()))
}

fn extract_7z_entry(
    entry: &sevenz_rust2::ArchiveEntry,
    input: &mut dyn Read,
    temp: &Path,
) -> Result<(), String> {
    if entry.is_anti_item() {
        return Ok(());
    }
    if entry.has_windows_attributes
        && entry.windows_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return Err("El 7z contiene enlaces, se aborta por seguridad.".into());
    }
    let name = entry.name();
    if name.trim().is_empty() {
        return Ok(());
    }
    let dest = safe_join(temp, name)?;
    if entry.is_directory() {
        fs::create_dir_all(&dest).map_err(io_err)?;
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(io_err)?;
    }
    let mut out = File::create(&dest).map_err(io_err)?;
    io::copy(input, &mut out).map_err(io_err)?;
    Ok(())
}

fn find_7z() -> Option<PathBuf> {
    let names = ["7z.exe", "7z", "7za.exe", "7za"];
    if let Ok(path) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path) {
            for name in names {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    let extra = [
        PathBuf::from(r"C:\Program Files\7-Zip\7z.exe"),
        PathBuf::from(r"C:\Program Files (x86)\7-Zip\7z.exe"),
    ];
    extra.into_iter().find(|path| path.is_file())
}

pub(super) fn extract_with_7z(archive: &Path, temp: &Path) -> Result<(), String> {
    let seven = find_7z().ok_or_else(|| "No se pudo extraer el RAR.".to_string())?;
    let listed = Command::new(&seven)
        .args(["l", "-slt", "-ba"])
        .arg(archive)
        .output()
        .map_err(|e| format!("No se pudo ejecutar 7-Zip: {e}"))?;
    if !listed.status.success() {
        return Err(format!(
            "7-Zip no pudo leer el archivo: {}",
            String::from_utf8_lossy(&listed.stderr).trim()
        ));
    }
    let listing = String::from_utf8_lossy(&listed.stdout);
    for line in listing.lines() {
        let Some(path) = line.strip_prefix("Path = ") else {
            continue;
        };
        if path.is_empty() || path == archive.file_name().and_then(|n| n.to_str()).unwrap_or("") {
            continue;
        }
        safe_join(temp, path)?;
    }
    let output = Command::new(&seven)
        .arg("x")
        .arg("-y")
        .arg(format!("-o{}", temp.display()))
        .arg(archive)
        .output()
        .map_err(|e| format!("No se pudo extraer con 7-Zip: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "7-Zip no pudo extraer el archivo: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    verify_tree_within(temp, temp)
}

fn verify_tree_within(root: &Path, dir: &Path) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(io_err)?;
    for entry in entries {
        let entry = entry.map_err(io_err)?;
        let path = entry.path();
        if !is_within(root, &path) {
            return Err("La ruta sale de la carpeta de destino (zip-slip).".into());
        }
        if path.is_dir() {
            verify_tree_within(root, &path)?;
        }
    }
    Ok(())
}
