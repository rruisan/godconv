use crate::archives::errors::{io_err, links_err};
use crate::shared::paths::safe_join;
use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::path::Path;

pub(super) fn extract_tar_gz(archive: &Path, temp: &Path) -> Result<(), String> {
    let decoder = flate2::read::GzDecoder::new(File::open(archive).map_err(io_err)?);
    extract_tar_reader(decoder, temp)
}

pub(super) fn extract_tar_bz2(archive: &Path, temp: &Path) -> Result<(), String> {
    let decoder = bzip2::read::BzDecoder::new(File::open(archive).map_err(io_err)?);
    extract_tar_reader(decoder, temp)
}

pub(super) fn xz_bytes(archive: &Path) -> Result<Vec<u8>, String> {
    let mut input = BufReader::new(File::open(archive).map_err(io_err)?);
    let mut out = Vec::new();
    lzma_rs::xz_decompress(&mut input, &mut out).map_err(|e| {
        tr!(
            "No se pudo descomprimir tar.xz: {e}",
            "Could not decompress tar.xz: {e}"
        )
    })?;
    Ok(out)
}

pub(super) fn extract_tar_reader<R: Read>(reader: R, temp: &Path) -> Result<(), String> {
    let mut archive = tar::Archive::new(reader);
    archive.set_overwrite(false);
    let entries = archive
        .entries()
        .map_err(|e| tr!("Tar inválido: {e}", "Invalid tar: {e}"))?;
    for entry in entries {
        let mut entry = entry.map_err(|e| {
            tr!(
                "No se pudo leer una entrada del tar: {e}",
                "Could not read a tar entry: {e}"
            )
        })?;
        let header = entry.header().clone();
        if header.entry_type().is_symlink() || header.entry_type().is_hard_link() {
            return Err(links_err("tar"));
        }
        let path = entry.path().map_err(|e| {
            tr!(
                "Ruta inválida en el tar: {e}",
                "Invalid path in the tar: {e}"
            )
        })?;
        let name = path.to_string_lossy().into_owned();
        if name.trim().is_empty() {
            continue;
        }
        let dest = safe_join(temp, &name)?;
        if header.entry_type().is_dir() {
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
