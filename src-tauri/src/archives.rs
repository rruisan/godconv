use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::paths::{is_within, safe_join, unique_file};

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArchiveKind {
    Zip,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
    Gz,
    Bz2,
    Xz,
    SevenZ,
    Rar,
}

pub fn is_archive_path(path: &Path) -> bool {
    kind_of(path).is_some()
}

pub fn is_archive_set_path(path: &Path) -> bool {
    if is_archive_path(path) {
        return true;
    }
    let Some(name) = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
    else {
        return false;
    };
    name.ends_with(".rev") || is_followup_volume(&name)
}

fn kind_of(path: &Path) -> Option<ArchiveKind> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())?;
    if name.ends_with(".rev") {
        return None;
    }
    if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        return Some(ArchiveKind::TarGz);
    }
    if name.ends_with(".tar.bz2") || name.ends_with(".tbz") || name.ends_with(".tbz2") {
        return Some(ArchiveKind::TarBz2);
    }
    if name.ends_with(".tar.xz") || name.ends_with(".txz") {
        return Some(ArchiveKind::TarXz);
    }
    if name.ends_with(".tar") {
        return Some(ArchiveKind::Tar);
    }
    if name.ends_with(".zip") {
        return Some(ArchiveKind::Zip);
    }
    if name.ends_with(".gz") {
        return Some(ArchiveKind::Gz);
    }
    if name.ends_with(".bz2") {
        return Some(ArchiveKind::Bz2);
    }
    if name.ends_with(".xz") {
        return Some(ArchiveKind::Xz);
    }
    if is_7z_name(&name) {
        return Some(ArchiveKind::SevenZ);
    }
    if is_first_rar_volume(&name) {
        return Some(ArchiveKind::Rar);
    }
    if is_followup_volume(&name) {
        return None;
    }
    peek_magic(path)
}

fn is_7z_name(name: &str) -> bool {
    name.ends_with(".7z") || name.ends_with(".7z.001") || name.ends_with(".cb7")
}

fn is_first_rar_volume(name: &str) -> bool {
    if is_followup_volume(name) {
        return false;
    }
    name.ends_with(".rar") || name.ends_with(".rar5") || name.ends_with(".cbr")
}

fn is_followup_volume(name: &str) -> bool {
    if let Some(stem) = name.strip_suffix(".rar") {
        if let Some(idx) = stem.rfind(".part") {
            let num = &stem[idx + 5..];
            if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
                return num.parse::<u32>().unwrap_or(0) != 1;
            }
        }
    }
    if let Some((_, ext)) = name.rsplit_once('.') {
        if ext.len() == 3
            && ext.starts_with('r')
            && ext.as_bytes()[1].is_ascii_digit()
            && ext.as_bytes()[2].is_ascii_digit()
        {
            return true;
        }
    }
    if let Some((_, vol)) = name.rsplit_once(".7z.") {
        if !vol.is_empty() && vol.chars().all(|c| c.is_ascii_digit()) {
            return vol.parse::<u32>().unwrap_or(0) != 1;
        }
    }
    false
}

fn peek_magic(path: &Path) -> Option<ArchiveKind> {
    let mut buf = [0u8; 8];
    let mut file = File::open(path).ok()?;
    let n = file.read(&mut buf).ok()?;
    if n >= 6 && buf[..6] == [0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c] {
        return Some(ArchiveKind::SevenZ);
    }
    if n >= 7 && buf[..4] == *b"Rar!" && buf[4] == 0x1a && buf[5] == 0x07 {
        return Some(ArchiveKind::Rar);
    }
    if n >= 4 && &buf[..2] == b"PK" {
        return Some(ArchiveKind::Zip);
    }
    if n >= 3 && buf[0] == 0x1f && buf[1] == 0x8b {
        return Some(ArchiveKind::TarGz);
    }
    if n >= 3 && &buf[..3] == b"BZh" {
        return Some(ArchiveKind::TarBz2);
    }
    if n >= 6 && buf[..6] == [0xfd, b'7', b'z', b'X', b'Z', 0x00] {
        return Some(ArchiveKind::TarXz);
    }
    None
}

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
        return Err("El archivo comprimido aún no está completo.".into());
    }
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("No se pudo crear la carpeta de destino: {e}"))?;

    let temp = dest_dir
        .parent()
        .unwrap_or(dest_dir)
        .join(format!(".godconv-unpack-{}", uuid::Uuid::new_v4()));
    if let Err(err) = fs::create_dir_all(&temp) {
        return Err(format!("No se pudo crear la carpeta temporal: {err}"));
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

fn extract_into(archive: &Path, temp: &Path) -> Result<(), String> {
    match kind_of(archive).ok_or_else(|| "Formato comprimido no soportado.".to_string())? {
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
                    lzma_rs::xz_decompress(&mut input, &mut output)
                        .map_err(|e| format!("No se pudo descomprimir xz: {e}"))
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
            lzma_rs::xz_decompress(&mut input, &mut output)
                .map_err(|e| format!("No se pudo descomprimir xz: {e}"))
        }),
        ArchiveKind::SevenZ => extract_7z(archive, temp),
        ArchiveKind::Rar => extract_rar(archive, temp),
    }
}

fn dir_is_empty(path: &Path) -> bool {
    fs::read_dir(path)
        .map(|mut entries| entries.next().is_none())
        .unwrap_or(true)
}

fn extract_tar_gz(archive: &Path, temp: &Path) -> Result<(), String> {
    let decoder = flate2::read::GzDecoder::new(File::open(archive).map_err(io_err)?);
    extract_tar_reader(decoder, temp)
}

fn extract_tar_bz2(archive: &Path, temp: &Path) -> Result<(), String> {
    let decoder = bzip2::read::BzDecoder::new(File::open(archive).map_err(io_err)?);
    extract_tar_reader(decoder, temp)
}

fn xz_bytes(archive: &Path) -> Result<Vec<u8>, String> {
    let mut input = BufReader::new(File::open(archive).map_err(io_err)?);
    let mut out = Vec::new();
    lzma_rs::xz_decompress(&mut input, &mut out)
        .map_err(|e| format!("No se pudo descomprimir tar.xz: {e}"))?;
    Ok(out)
}

fn extract_single<F>(archive: &Path, temp: &Path, suffix: &str, decode: F) -> Result<(), String>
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

fn extract_zip(archive: &Path, temp: &Path) -> Result<(), String> {
    let file = File::open(archive).map_err(io_err)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("Zip inválido: {e}"))?;
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|e| format!("No se pudo leer una entrada del zip: {e}"))?;
        let Some(enclosed) = entry.enclosed_name() else {
            return Err("El zip contiene una ruta insegura (zip-slip).".into());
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

fn extract_tar_reader<R: Read>(reader: R, temp: &Path) -> Result<(), String> {
    let mut archive = tar::Archive::new(reader);
    archive.set_overwrite(false);
    let entries = archive
        .entries()
        .map_err(|e| format!("Tar inválido: {e}"))?;
    for entry in entries {
        let mut entry = entry.map_err(|e| format!("No se pudo leer una entrada del tar: {e}"))?;
        let header = entry.header().clone();
        if header.entry_type().is_symlink() || header.entry_type().is_hard_link() {
            return Err("El tar contiene enlaces, se aborta por seguridad.".into());
        }
        let path = entry
            .path()
            .map_err(|e| format!("Ruta inválida en el tar: {e}"))?;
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

fn extract_7z(archive: &Path, temp: &Path) -> Result<(), String> {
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

fn path_has_unrar_masks(path: &Path) -> bool {
    path.to_string_lossy()
        .chars()
        .any(|ch| matches!(ch, '[' | ']' | '*' | '?' | '<' | '>'))
}

fn rar_set_prefix(name: &str) -> String {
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

fn extract_rar(archive: &Path, temp: &Path) -> Result<(), String> {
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

fn extract_with_7z(archive: &Path, temp: &Path) -> Result<(), String> {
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

fn sevenz_err(msg: &str) -> String {
    if looks_incomplete(msg) {
        return "El archivo comprimido aún no está completo.".into();
    }
    if msg.to_ascii_lowercase().contains("password") || msg.to_ascii_lowercase().contains("encrypt")
    {
        return "El 7z está protegido con contraseña.".into();
    }
    format!("No se pudo extraer el 7z: {msg}")
}

fn rar_err(err: impl std::fmt::Display) -> String {
    let msg = err.to_string();
    if looks_incomplete(&msg) {
        return "El archivo comprimido aún no está completo.".into();
    }
    if msg.to_ascii_lowercase().contains("password") || msg.to_ascii_lowercase().contains("encrypt")
    {
        return "El RAR está protegido con contraseña.".into();
    }
    format!("No se pudo extraer el RAR: {msg}")
}

fn looks_incomplete(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("next volume")
        || lower.contains("cannot find volume")
        || lower.contains("unexpected end")
        || lower.contains("unexpected eof")
        || lower.contains("truncated")
        || lower.contains("incomplete")
}

fn merge_tree(temp: &Path, dest: &Path) -> Result<Vec<PathBuf>, String> {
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

fn io_err(err: io::Error) -> String {
    format!("Error de archivo: {err}")
}

#[cfg(test)]
mod tests {
    use super::{
        extract_into, is_archive_path, is_archive_set_path, path_has_unrar_masks, rar_set_prefix,
        unpack_completed,
    };
    use crate::paths::safe_join;
    use std::fs;
    use std::io::Write;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "godconv-{}-{}-{}",
            label,
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_zip_extension() {
        assert!(is_archive_path(std::path::Path::new("clip.zip")));
        assert!(is_archive_path(std::path::Path::new("pack.tar.gz")));
        assert!(is_archive_path(std::path::Path::new("pack.7z")));
        assert!(is_archive_path(std::path::Path::new("pack.7z.001")));
        assert!(is_archive_path(std::path::Path::new("pack.rar")));
        assert!(is_archive_path(std::path::Path::new("pack.part1.rar")));
        assert!(is_archive_path(std::path::Path::new("pack.part01.rar")));
        assert!(!is_archive_path(std::path::Path::new("clip.mp4")));
        assert!(!is_archive_path(std::path::Path::new("pack.part2.rar")));
        assert!(!is_archive_path(std::path::Path::new("pack.r00")));
        assert!(!is_archive_path(std::path::Path::new("pack.7z.002")));
        assert!(!is_archive_path(std::path::Path::new("pack.part1.rev")));
        assert!(is_archive_set_path(std::path::Path::new("pack.part2.rar")));
        assert!(is_archive_set_path(std::path::Path::new("pack.part1.rev")));
        assert!(is_archive_set_path(std::path::Path::new("pack.r00")));
        assert!(path_has_unrar_masks(std::path::Path::new(
            r"C:\dl\Pulp Fiction [MicroHD]\a.part1.rar"
        )));
        assert!(!path_has_unrar_masks(std::path::Path::new(
            r"C:\dl\pulp\part1.rar"
        )));
        assert_eq!(rar_set_prefix("AlFi.part1.rar"), "alfi");
        assert_eq!(rar_set_prefix("AlFi.part7.rar"), "alfi");
    }

    #[test]
    fn detects_7z_and_rar_magic() {
        let dir = temp_dir("magic");
        let seven = dir.join("sin-ext");
        fs::write(&seven, [0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c, 0, 0]).unwrap();
        assert!(is_archive_path(&seven));
        let rar = dir.join("tambien-sin-ext");
        fs::write(&rar, *b"Rar!\x1a\x07\x01\x00").unwrap();
        assert!(is_archive_path(&rar));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn zip_extracts_and_removes_archive() {
        let dir = temp_dir("zip-ok");
        let zip_path = dir.join("pack.zip");
        {
            let file = fs::File::create(&zip_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            zip.start_file("inside/hola.txt", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"hola").unwrap();
            zip.finish().unwrap();
        }
        let files = unpack_completed(&zip_path, &dir, None, true).unwrap();
        assert!(dir.join("inside").join("hola.txt").is_file());
        assert_eq!(
            fs::read(dir.join("inside").join("hola.txt")).unwrap(),
            b"hola"
        );
        assert!(!zip_path.exists());
        assert!(files.iter().any(|p| p.ends_with("hola.txt")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn zip_slip_cleans_temp_and_keeps_archive() {
        let dir = temp_dir("zip-slip");
        let zip_path = dir.join("evil.zip");
        {
            let file = fs::File::create(&zip_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            zip.start_file("../evil.txt", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"nope").unwrap();
            zip.finish().unwrap();
        }
        let err = unpack_completed(&zip_path, &dir, None, true).unwrap_err();
        assert!(err.to_ascii_lowercase().contains("zip-slip") || err.contains("insegura"));
        assert!(zip_path.is_file());
        assert!(!dir.join("evil.txt").exists());
        let leftover_dirs = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_dir())
            .count();
        assert_eq!(leftover_dirs, 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sevenz_extracts_and_removes_archive() {
        let dir = temp_dir("7z-ok");
        let archive = dir.join("pack.7z");
        {
            let mut writer = sevenz_rust2::ArchiveWriter::create(&archive).unwrap();
            writer
                .push_archive_entry(
                    sevenz_rust2::ArchiveEntry::new_file("inside/hola.txt"),
                    Some(std::io::Cursor::new(b"hola")),
                )
                .unwrap();
            writer.finish().unwrap();
        }
        let files = unpack_completed(&archive, &dir, None, true).unwrap();
        assert!(dir.join("inside").join("hola.txt").is_file());
        assert_eq!(
            fs::read(dir.join("inside").join("hola.txt")).unwrap(),
            b"hola"
        );
        assert!(!archive.exists());
        assert!(files.iter().any(|p| p.ends_with("hola.txt")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sevenz_slip_cleans_temp_and_keeps_archive() {
        let dir = temp_dir("7z-slip");
        let archive = dir.join("evil.7z");
        {
            let mut writer = sevenz_rust2::ArchiveWriter::create(&archive).unwrap();
            writer
                .push_archive_entry(
                    sevenz_rust2::ArchiveEntry::new_file("../evil.txt"),
                    Some(std::io::Cursor::new(b"nope")),
                )
                .unwrap();
            writer.finish().unwrap();
        }
        let err = unpack_completed(&archive, &dir, None, true).unwrap_err();
        assert!(
            err.to_ascii_lowercase().contains("zip-slip")
                || err.contains("insegura")
                || err.contains("no es segura")
        );
        assert!(archive.is_file());
        assert!(!dir.join("evil.txt").exists());
        let leftover_dirs = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_dir())
            .count();
        assert_eq!(leftover_dirs, 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_extract_does_not_leave_half_output() {
        let dir = temp_dir("zip-fail");
        let zip_path = dir.join("bad.zip");
        fs::write(&zip_path, b"not-a-zip").unwrap();
        assert!(unpack_completed(&zip_path, &dir, None, true).is_err());
        assert!(zip_path.is_file());
        let names: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name())
            .collect();
        assert_eq!(names.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn safe_join_used_during_extract() {
        let dir = temp_dir("join");
        assert!(safe_join(&dir, "../x").is_err());
        extract_into(std::path::Path::new("missing.zip"), &dir).unwrap_err();
        let _ = fs::remove_dir_all(&dir);
    }
}
