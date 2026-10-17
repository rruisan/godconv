//! Archivos comprimidos de un solo flujo (`.gz`, `.bz2`, `.xz` sin tar).

use crate::archives::errors::io_err;
use crate::shared::paths::safe_join;
use std::fs::{self, File};
use std::path::Path;

pub(super) fn extract_single<F>(
    archive: &Path,
    temp: &Path,
    suffix: &str,
    decode: F,
) -> Result<(), String>
where
    F: FnOnce(File, File) -> Result<(), String>,
{
    let name = inner_name(archive, suffix);
    let dest = safe_join(temp, &name)?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(io_err)?;
    }
    let input = File::open(archive).map_err(io_err)?;
    let output = File::create(&dest).map_err(io_err)?;
    decode(input, output)
}

fn inner_name(archive: &Path, suffix: &str) -> String {
    let file_name = archive
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "archivo".into());
    let cut = suffix.len() + 1;
    let stripped = if file_name.len() > cut
        && file_name
            .get(file_name.len() - cut..)
            .map(|end| end.eq_ignore_ascii_case(&format!(".{suffix}")))
            .unwrap_or(false)
    {
        file_name[..file_name.len() - cut].to_string()
    } else {
        file_name
    };
    if stripped.trim().is_empty() {
        "archivo".into()
    } else {
        stripped
    }
}
