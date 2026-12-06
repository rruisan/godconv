use super::detect::{is_archive_path, is_archive_set_path};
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

// --- RAR y 7z con 7-Zip ----------------------------------------------------------
// Fixtures hechas con WinRAR en `tests/fixtures/rar`. Necesitan el sidecar de 7-Zip
// (`npm run fetch-tools`) o un 7-Zip instalado; si no hay, se saltan con un aviso.

fn rar_fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("rar")
        .join(name)
}

fn have_7zip() -> bool {
    let ok = super::seven_zip::available();
    if !ok {
        eprintln!("7-Zip no disponible: se saltan los tests de RAR");
    }
    ok
}

/// Copia las fixtures `names` a una carpeta nueva y devuelve (carpeta, primera copia).
fn stage_rar(label: &str, names: &[&str]) -> (PathBuf, PathBuf) {
    let dir = temp_dir(label);
    for name in names {
        fs::copy(rar_fixture(name), dir.join(name)).unwrap();
    }
    let first = dir.join(names[0]);
    (dir, first)
}

fn assert_sample_tree(dir: &std::path::Path) {
    assert_eq!(fs::read(dir.join("a.txt")).unwrap(), b"hola");
    assert_eq!(
        fs::read_to_string(dir.join("carpeta [x]").join("Película ñ [1080p].txt")).unwrap(),
        "ñandú ❤️"
    );
    assert!(dir.join("vacía").is_dir());
}

fn no_unpack_leftovers(dir: &std::path::Path) -> bool {
    !fs::read_dir(dir).unwrap().filter_map(|e| e.ok()).any(|e| {
        e.file_name()
            .to_string_lossy()
            .starts_with(".godconv-unpack")
    })
}

#[test]
fn rar5_rar4_and_solid_extract() {
    if !have_7zip() {
        return;
    }
    for name in ["rar5 [MicroHD].rar", "rar4.rar", "solid.rar"] {
        let (dir, archive) = stage_rar("rar-ok", &[name]);
        let out = dir.join("out");
        let files = unpack_completed(&archive, &out, None, true).unwrap();
        assert_sample_tree(&out);
        assert!(!archive.exists(), "{name}: el archivo debería borrarse");
        assert!(files.iter().any(|p| p.ends_with("a.txt")), "{name}");
        assert!(no_unpack_leftovers(&dir), "{name}");
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn rar_multivolume_both_namings() {
    if !have_7zip() {
        return;
    }
    let sets: [&[&str]; 2] = [
        &[
            "vol [x].part1.rar",
            "vol [x].part2.rar",
            "vol [x].part3.rar",
        ],
        &["old.rar", "old.r00", "old.r01"],
    ];
    for set in sets {
        let (dir, archive) = stage_rar("rar-vol", set);
        let out = dir.join("out");
        unpack_completed(&archive, &out, None, false).unwrap();
        assert_sample_tree(&out);
        let big = fs::read(out.join("carpeta [x]").join("sub").join("bin.dat")).unwrap();
        assert_eq!(big.len(), 45_000, "{set:?}");
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn rar_missing_volume_is_incomplete_and_leaves_nothing() {
    if !have_7zip() {
        return;
    }
    let (dir, archive) = stage_rar("rar-miss", &["vol [x].part1.rar", "vol [x].part2.rar"]);
    let out = dir.join("out");
    let err = unpack_completed(&archive, &out, None, true).unwrap_err();
    assert!(err.contains("aún no está completo"), "{err}");
    assert!(archive.is_file());
    assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
    assert!(no_unpack_leftovers(&dir));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rar_with_password_is_reported() {
    if !have_7zip() {
        return;
    }
    for name in ["crypt.rar", "hcrypt.rar"] {
        let (dir, archive) = stage_rar("rar-pass", &[name]);
        let err = unpack_completed(&archive, &dir.join("out"), None, true).unwrap_err();
        assert!(err.contains("contraseña"), "{name}: {err}");
        assert!(archive.is_file());
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn rar_with_links_is_refused() {
    if !have_7zip() {
        return;
    }
    let (dir, archive) = stage_rar("rar-link", &["link.rar"]);
    let out = dir.join("out");
    let err = unpack_completed(&archive, &out, None, true).unwrap_err();
    assert!(err.contains("enlaces"), "{err}");
    assert!(archive.is_file());
    assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rar_truncated_fails_without_output() {
    if !have_7zip() {
        return;
    }
    let dir = temp_dir("rar-trunc");
    let bytes = fs::read(rar_fixture("old.rar")).unwrap();
    let archive = dir.join("cortado.rar");
    fs::write(&archive, &bytes[..bytes.len() / 2]).unwrap();
    let out = dir.join("out");
    let err = unpack_completed(&archive, &out, None, true).unwrap_err();
    eprintln!("RAR cortado: {err}");
    assert!(archive.is_file());
    assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
    assert!(no_unpack_leftovers(&dir));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn sevenz_split_volumes_fall_back_to_7zip() {
    if !have_7zip() {
        return;
    }
    let dir = temp_dir("7z-split");
    let src = dir.join("src").join("inside");
    fs::create_dir_all(&src).unwrap();
    let payload: Vec<u8> = (0..60_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    fs::write(src.join("datos.bin"), &payload).unwrap();
    let seven = super::seven_zip::tests_support::bin().unwrap();
    let status = std::process::Command::new(seven)
        .args(["a", "-mx0", "-v20k", "-bso0", "-bsp0"])
        .arg(dir.join("pack.7z"))
        .arg(&src)
        .status()
        .unwrap();
    assert!(status.success());
    let first = dir.join("pack.7z.001");
    assert!(first.is_file() && dir.join("pack.7z.002").is_file());
    let out = dir.join("out");
    unpack_completed(&first, &out, None, false).unwrap();
    assert_eq!(
        fs::read(out.join("inside").join("datos.bin")).unwrap(),
        payload
    );
    let _ = fs::remove_dir_all(&dir);
}
