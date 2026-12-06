use crate::archives::compressed::extract_single;
use crate::archives::detect::{is_archive_path, kind_of, ArchiveKind};
use crate::archives::errors::{incomplete, io_err};
use crate::archives::merge::merge_tree;
use crate::archives::rar::extract_rar;
use crate::archives::sevenz::extract_7z;
use crate::archives::tarball::{extract_tar_bz2, extract_tar_gz, extract_tar_reader, xz_bytes};
use crate::archives::zipfile::extract_zip;
use std::fs::{self, File};
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub fn wait_file_complete(path: &Path, expected_size: Option<u64>) -> bool {
    if !path.is_file() {
        return false;
    }
    let Ok(first) = fs::metadata(path) else {
        return false;
    };
    if let Some(expected) = expected_size {
        if expected > 0 && first.len() != expected {
            return false;
        }
    }
    std::thread::sleep(Duration::from_millis(250));
    let Ok(second) = fs::metadata(path) else {
        return false;
    };
    second.len() == first.len() && second.len() > 0
}

pub fn unpack_completed(
    archive: &Path,
    dest_dir: &Path,
    expected_size: Option<u64>,
    remove_archive: bool,
) -> Result<Vec<PathBuf>, String> {
    if !is_archive_path(archive) {
        return Ok(Vec::new());
    }
    if !wait_file_complete(archive, expected_size) {
        return Err(incomplete());
    }
    fs::create_dir_all(dest_dir).map_err(|e| {
        tr!(
            "No se pudo crear la carpeta de destino: {e}",
            "Could not create the destination folder: {e}"
        )
    })?;

    let temp = dest_dir
        .parent()
        .unwrap_or(dest_dir)
        .join(format!(".godconv-unpack-{}", uuid::Uuid::new_v4()));
    if let Err(err) = fs::create_dir_all(&temp) {
        return Err(tr!(
            "No se pudo crear la carpeta temporal: {err}",
            "Could not create the temporary folder: {err}"
        ));
    }

    let extracted = match extract_into(archive, &temp) {
        Ok(()) => merge_tree(&temp, dest_dir),
        Err(err) => {
            let _ = fs::remove_dir_all(&temp);
            return Err(err);
        }
    };

    let _ = fs::remove_dir_all(&temp);
    match extracted {
        Ok(files) => {
            if remove_archive {
                let _ = fs::remove_file(archive);
            }
            Ok(files)
        }
        Err(err) => Err(err),
    }
}

pub(super) fn extract_into(archive: &Path, temp: &Path) -> Result<(), String> {
    let kind = kind_of(archive).ok_or_else(|| {
        tr_str!(
            "Formato comprimido no soportado.",
            "Unsupported archive format."
        )
        .to_string()
    })?;
    match kind {
        ArchiveKind::Zip => extract_zip(archive, temp),
        ArchiveKind::Tar => extract_tar_reader(File::open(archive).map_err(io_err)?, temp),
        ArchiveKind::TarGz => {
            let tar_result = extract_tar_gz(archive, temp);
            if tar_result.is_ok() || !dir_is_empty(temp) {
                tar_result
            } else {
                extract_single(archive, temp, "gz", |input, mut output| {
                    let mut decoder = flate2::read::GzDecoder::new(input);
                    io::copy(&mut decoder, &mut output)
                        .map(|_| ())
                        .map_err(io_err)
                })
            }
        }
        ArchiveKind::TarBz2 => {
            let tar_result = extract_tar_bz2(archive, temp);
            if tar_result.is_ok() || !dir_is_empty(temp) {
                tar_result
            } else {
                extract_single(archive, temp, "bz2", |input, mut output| {
                    let mut decoder = bzip2::read::BzDecoder::new(input);
                    io::copy(&mut decoder, &mut output)
                        .map(|_| ())
                        .map_err(io_err)
                })
            }
        }
        ArchiveKind::TarXz => {
            let tar_result = xz_bytes(archive)
                .and_then(|bytes| extract_tar_reader(std::io::Cursor::new(bytes), temp));
            if tar_result.is_ok() || !dir_is_empty(temp) {
                tar_result
            } else {
                extract_single(archive, temp, "xz", |input, mut output| {
                    let mut input = BufReader::new(input);
                    lzma_rs::xz_decompress(&mut input, &mut output).map_err(xz_err)
                })
            }
        }
        ArchiveKind::Gz => extract_single(archive, temp, "gz", |input, mut output| {
            let mut decoder = flate2::read::GzDecoder::new(input);
            io::copy(&mut decoder, &mut output)
                .map(|_| ())
                .map_err(io_err)
        }),
        ArchiveKind::Bz2 => extract_single(archive, temp, "bz2", |input, mut output| {
            let mut decoder = bzip2::read::BzDecoder::new(input);
            io::copy(&mut decoder, &mut output)
                .map(|_| ())
                .map_err(io_err)
        }),
        ArchiveKind::Xz => extract_single(archive, temp, "xz", |input, mut output| {
            let mut input = BufReader::new(input);
            lzma_rs::xz_decompress(&mut input, &mut output).map_err(xz_err)
        }),
        ArchiveKind::SevenZ => extract_7z(archive, temp),
        ArchiveKind::Rar => extract_rar(archive, temp),
    }
}

fn xz_err(err: lzma_rs::error::Error) -> String {
    tr!(
        "No se pudo descomprimir xz: {err}",
        "Could not decompress xz: {err}"
    )
}

fn dir_is_empty(path: &Path) -> bool {
    fs::read_dir(path)
        .map(|mut entries| entries.next().is_none())
        .unwrap_or(true)
}
