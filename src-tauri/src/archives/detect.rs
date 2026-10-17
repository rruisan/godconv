use std::fs::File;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ArchiveKind {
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

pub(super) fn kind_of(path: &Path) -> Option<ArchiveKind> {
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

pub(super) fn is_first_rar_volume(name: &str) -> bool {
    if is_followup_volume(name) {
        return false;
    }
    name.ends_with(".rar") || name.ends_with(".rar5") || name.ends_with(".cbr")
}

pub(super) fn is_followup_volume(name: &str) -> bool {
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
