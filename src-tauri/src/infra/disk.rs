//! En qué disco físico vive una ruta, para no poner a dos lectores a la vez sobre el
//! mismo disco (en un disco duro, dos lecturas a la par se pasan el tiempo buscando).

use std::path::Path;

use windows::core::HSTRING;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_SHARE_READ, FILE_SHARE_WRITE, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, OPEN_EXISTING,
};
use windows::Win32::System::Ioctl::VOLUME_DISK_EXTENTS;
use windows::Win32::System::IO::DeviceIoControl;

/// `disk:N` si se sabe el disco físico; si no, el punto de montaje (`J:\`).
/// Dos particiones del mismo disco comparten clave; un volumen repartido entre
/// varios discos se trata como uno solo.
pub fn disk_key(path: &Path) -> String {
    let Some(mount) = mount_point(path) else {
        return fallback_key(path);
    };
    match disk_number(&mount) {
        Some(n) => format!("disk:{n}"),
        None => mount.to_lowercase(),
    }
}

fn fallback_key(path: &Path) -> String {
    path.components()
        .next()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn mount_point(path: &Path) -> Option<String> {
    let mut buf = [0u16; 1024];
    unsafe { GetVolumePathNameW(&HSTRING::from(path.as_os_str()), &mut buf) }.ok()?;
    wide_to_string(&buf)
}

fn disk_number(mount: &str) -> Option<u32> {
    let mut buf = [0u16; 128];
    unsafe { GetVolumeNameForVolumeMountPointW(&HSTRING::from(mount), &mut buf) }.ok()?;
    // `\\?\Volume{…}\` → sin la barra final abre el volumen, no su raíz.
    let volume = wide_to_string(&buf)?;
    let volume = volume.trim_end_matches('\\');
    unsafe {
        // Sin derechos de lectura: esta consulta no los pide y así no hace falta ser admin.
        let handle = CreateFileW(
            &HSTRING::from(volume),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
        .ok()?;
        let mut extents = VOLUME_DISK_EXTENTS::default();
        let mut returned = 0u32;
        let ok = DeviceIoControl(
            handle,
            IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
            None,
            0,
            Some((&mut extents as *mut VOLUME_DISK_EXTENTS).cast()),
            size_of::<VOLUME_DISK_EXTENTS>() as u32,
            Some(&mut returned),
            None,
        );
        let _ = CloseHandle(handle);
        // Varios discos (volumen distribuido) devuelve ERROR_MORE_DATA: no hay uno solo.
        ok.ok()?;
        (extents.NumberOfDiskExtents == 1).then_some(extents.Extents[0].DiskNumber)
    }
}

fn wide_to_string(buf: &[u16]) -> Option<String> {
    let len = buf.iter().position(|c| *c == 0)?;
    (len > 0).then(|| String::from_utf16_lossy(&buf[..len]))
}

#[cfg(test)]
mod tests {
    use super::disk_key;
    use std::path::Path;

    #[test]
    fn same_volume_same_key() {
        let tmp = std::env::temp_dir();
        let a = disk_key(&tmp);
        assert!(!a.is_empty());
        assert_eq!(a, disk_key(&tmp.join("no-existe").join("x.mkv")));
    }

    #[test]
    fn unknown_paths_still_get_a_key() {
        assert!(!disk_key(Path::new("Q:\\nada\\x.mkv")).is_empty());
    }
}
