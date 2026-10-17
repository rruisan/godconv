use crate::archives::detect::{is_first_rar_volume, is_followup_volume};
use crate::archives::errors::{io_err, rar_err};
use crate::archives::sevenz::extract_with_7z;
use crate::archives::FILE_ATTRIBUTE_REPARSE_POINT;
use crate::shared::paths::safe_join;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) fn path_has_unrar_masks(path: &Path) -> bool {
    path.to_string_lossy()
        .chars()
        .any(|ch| matches!(ch, '[' | ']' | '*' | '?' | '<' | '>'))
}

pub(super) fn rar_set_prefix(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if let Some(idx) = lower.rfind(".part") {
        return lower[..idx].to_string();
    }
    if let Some(stripped) = lower.strip_suffix(".rar5") {
        return stripped.to_string();
    }
    if let Some(stripped) = lower.strip_suffix(".rar") {
        return stripped.to_string();
    }
    lower
}

fn is_rar_data_volume(path: &Path) -> bool {
    let Some(name) = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
    else {
        return false;
    };
    if name.ends_with(".rev") {
        return false;
    }
    is_first_rar_volume(&name) || is_followup_volume(&name)
}

fn stage_rar_set(archive: &Path) -> Result<(PathBuf, Option<PathBuf>), String> {
    if !path_has_unrar_masks(archive) {
        return Ok((archive.to_path_buf(), None));
    }
    let parent = archive
        .parent()
        .ok_or_else(|| "Ruta de RAR inválida.".to_string())?;
    let archive_name = archive
        .file_name()
        .ok_or_else(|| "Ruta de RAR inválida.".to_string())?;
    let prefix = rar_set_prefix(&archive_name.to_string_lossy());
    let stage = std::env::temp_dir().join(format!("godconv-rar-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&stage).map_err(io_err)?;
    let entries = fs::read_dir(parent).map_err(io_err)?;
    for entry in entries {
        let entry = entry.map_err(io_err)?;
        let from = entry.path();
        if !is_rar_data_volume(&from) {
            continue;
        }
        let name = entry.file_name();
        if rar_set_prefix(&name.to_string_lossy()) != prefix {
            continue;
        }
        let to = stage.join(&name);
        if fs::hard_link(&from, &to).is_err() {
            fs::copy(&from, &to).map_err(io_err)?;
        }
    }
    let staged = stage.join(archive_name);
    if !staged.is_file() {
        let _ = fs::remove_dir_all(&stage);
        return Err("No se pudo preparar el RAR para extraerlo.".into());
    }
    Ok((staged, Some(stage)))
}

pub(super) fn extract_rar(archive: &Path, temp: &Path) -> Result<(), String> {
    let staged = stage_rar_set(archive);
    let unrar_err = match &staged {
        Ok((path, _)) => extract_rar_unrar(path, temp).err(),
        Err(err) => Some(err.clone()),
    };
    if let Ok((_, Some(dir))) = &staged {
        let _ = fs::remove_dir_all(dir);
    }
    if unrar_err.is_none() {
        return Ok(());
    }
    match extract_with_7z(archive, temp) {
        Ok(()) => Ok(()),
        Err(seven_err) => Err(unrar_err.unwrap_or(seven_err)),
    }
}

fn extract_rar_unrar(archive: &Path, temp: &Path) -> Result<(), String> {
    let opened = unrar::Archive::new(archive)
        .open_for_processing()
        .map_err(rar_err)?;
    let mut current = Some(opened);
    while let Some(cursor) = current.take() {
        let Some(header) = cursor.read_header().map_err(rar_err)? else {
            break;
        };
        let name = header.entry().filename.to_string_lossy().into_owned();
        let is_dir = header.entry().is_directory();
        let is_encrypted = header.entry().is_encrypted();
        let attrs = header.entry().file_attr;
        if is_encrypted {
            return Err("El RAR está protegido con contraseña.".into());
        }
        if attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err("El RAR contiene enlaces, se aborta por seguridad.".into());
        }
        if name.trim().is_empty() {
            current = Some(header.skip().map_err(rar_err)?);
            continue;
        }
        let dest = safe_join(temp, &name)?;
        if is_dir {
            fs::create_dir_all(&dest).map_err(io_err)?;
            current = Some(header.skip().map_err(rar_err)?);
            continue;
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(io_err)?;
        }
        let extract_dest = if path_has_unrar_masks(&dest) {
            temp.join(format!("__godconv-{}", uuid::Uuid::new_v4()))
        } else {
            dest.clone()
        };
        current = Some(header.extract_to(&extract_dest).map_err(rar_err)?);
        if extract_dest != dest {
            fs::rename(&extract_dest, &dest)
                .or_else(|_| {
                    fs::copy(&extract_dest, &dest).map(|_| ()).and_then(|_| {
                        fs::remove_file(&extract_dest).ok();
                        Ok(())
                    })
                })
                .map_err(io_err)?;
        }
    }
    Ok(())
}
