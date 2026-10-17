//! Paso de la carpeta temporal al destino sin pisar lo que ya hay.

use crate::archives::errors::io_err;
use crate::shared::paths::{is_within, unique_file};
use std::fs;
use std::path::{Path, PathBuf};

pub(super) fn merge_tree(temp: &Path, dest: &Path) -> Result<Vec<PathBuf>, String> {
    let mut created = Vec::new();
    let result = merge_tree_inner(temp, dest, dest, &mut created);
    if result.is_err() {
        for path in created.into_iter().rev() {
            if path.is_dir() {
                let _ = fs::remove_dir(&path);
            } else {
                let _ = fs::remove_file(&path);
            }
        }
        return result.map(|_| Vec::new());
    }
    result
}

fn merge_tree_inner(
    src: &Path,
    dest_root: &Path,
    dest: &Path,
    created: &mut Vec<PathBuf>,
) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let entries = fs::read_dir(src).map_err(io_err)?;
    for entry in entries {
        let entry = entry.map_err(io_err)?;
        let from = entry.path();
        let name = entry.file_name();
        let meta = entry.metadata().map_err(io_err)?;
        if meta.is_dir() {
            let to = dest.join(&name);
            if !is_within(dest_root, &to) {
                return Err("La ruta sale de la carpeta de destino (zip-slip).".into());
            }
            if !to.exists() {
                fs::create_dir_all(&to).map_err(io_err)?;
                created.push(to.clone());
            }
            files.extend(merge_tree_inner(&from, dest_root, &to, created)?);
        } else {
            let tentative = dest.join(&name);
            if !is_within(dest_root, &tentative) {
                return Err("La ruta sale de la carpeta de destino (zip-slip).".into());
            }
            let to = if tentative.exists() {
                unique_file(dest, &name.to_string_lossy())
            } else {
                tentative
            };
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).map_err(io_err)?;
            }
            move_file(&from, &to)?;
            created.push(to.clone());
            files.push(to);
        }
    }
    Ok(files)
}

fn move_file(from: &Path, to: &Path) -> Result<(), String> {
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(_) => {
            fs::copy(from, to).map_err(io_err)?;
            let _ = fs::remove_file(from);
            Ok(())
        }
    }
}
