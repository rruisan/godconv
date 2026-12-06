use crate::archives::errors::io_err;
use crate::shared::paths::safe_join;
use std::fs::{self, File};
use std::io;
use std::path::Path;

pub(super) fn extract_zip(archive: &Path, temp: &Path) -> Result<(), String> {
    let file = File::open(archive).map_err(io_err)?;
    let mut zip =
        zip::ZipArchive::new(file).map_err(|e| tr!("Zip inválido: {e}", "Invalid zip: {e}"))?;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|e| {
            tr!(
                "No se pudo leer una entrada del zip: {e}",
                "Could not read a zip entry: {e}"
            )
        })?;
        let Some(enclosed) = entry.enclosed_name() else {
            return Err(tr!(
                "El zip contiene una ruta insegura (zip-slip).",
                "The zip contains an unsafe path (zip-slip)."
            ));
        };
        let name = enclosed.to_string_lossy().into_owned();
        if name.trim().is_empty() {
            continue;
        }
        let dest = safe_join(temp, &name)?;
        if entry.is_dir() || name.ends_with('/') {
            fs::create_dir_all(&dest).map_err(io_err)?;
            continue;
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(io_err)?;
        }
        let mut out = File::create(&dest).map_err(io_err)?;
        io::copy(&mut entry, &mut out).map_err(io_err)?;
    }
    Ok(())
}
