//! 7z con `sevenz-rust2` (en proceso, sin dependencias) y, si no sabe leerlo (otro
//! método de compresión, volúmenes `.7z.001`…), con el 7-Zip que acompaña a la app.

use crate::archives::errors::{io_err, sevenz_err};
use crate::archives::seven_zip;
use crate::archives::FILE_ATTRIBUTE_REPARSE_POINT;
use crate::shared::paths::safe_join;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

pub(super) fn extract_7z(archive: &Path, temp: &Path) -> Result<(), String> {
    let Err(native) = extract_7z_native(archive, temp) else {
        return Ok(());
    };
    // Solo si el lector no entiende el formato: lo cifrado, incompleto o inseguro
    // no se reintenta.
    if !native.starts_with("No se pudo extraer el 7z:") || !seven_zip::available() {
        return Err(native);
    }
    tracing::info!(archive = %archive.display(), "7z con 7-Zip: {native}");
    clear_dir(temp)?;
    seven_zip::extract(archive, temp, "7z")
}

fn clear_dir(dir: &Path) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(io_err)? {
        let path = entry.map_err(io_err)?.path();
        if path.is_dir() {
            fs::remove_dir_all(&path).map_err(io_err)?;
        } else {
            fs::remove_file(&path).map_err(io_err)?;
        }
    }
    Ok(())
}

fn extract_7z_native(archive: &Path, temp: &Path) -> Result<(), String> {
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
