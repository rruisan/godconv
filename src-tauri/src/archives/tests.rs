use super::detect::{is_archive_path, is_archive_set_path};
use super::rar::{path_has_unrar_masks, rar_set_prefix};
use super::unpack::{extract_into, unpack_completed};
use crate::shared::paths::safe_join;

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
