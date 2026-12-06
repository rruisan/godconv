//! Cierra los procesos que cuelgan de la app (ffmpeg, ffprobe, yt-dlp, 7-Zip…) y los
//! que estos hayan lanzado, antes de que el instalador sustituya sus ejecutables.
//!
//! Se deja en paz a WebView2 (`msedgewebview2.exe`): se cierra solo y ordenadamente al
//! salir la app, y matarlo podría perder lo último guardado en `localStorage`.

use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetProcessTimes, OpenProcess, TerminateProcess,
    WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};

/// Cuánto se espera, como mucho, a que cada proceso termine de cerrarse.
const WAIT_MS: u32 = 3_000;

struct ProcessInfo {
    pid: u32,
    parent: u32,
    exe: String,
}

pub(super) fn terminate_all() {
    let me = unsafe { GetCurrentProcessId() };
    if let Some(my_start) = start_time(unsafe { GetCurrentProcess() }) {
        terminate_tree(me, my_start);
    }
}

/// Cierra lo que cuelga de `root` (sin `root`) y espera a que termine. Solo toca
/// procesos creados a partir de `not_before`: un PID reciclado no es nuestro.
fn terminate_tree(root: u32, not_before: u64) {
    let processes = snapshot();
    let doomed = descendants(root, &processes);
    let mut handles = Vec::new();
    for pid in doomed {
        let access = PROCESS_TERMINATE | PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
        let Ok(handle) = (unsafe { OpenProcess(access, false, pid) }) else {
            continue;
        };
        if start_time(handle).is_some_and(|start| start >= not_before)
            && unsafe { TerminateProcess(handle, 1) }.is_ok()
        {
            tracing::info!(pid, "proceso hijo cerrado antes de actualizar");
            handles.push(handle);
        } else {
            let _ = unsafe { CloseHandle(handle) };
        }
    }
    for handle in handles {
        unsafe {
            WaitForSingleObject(handle, WAIT_MS);
            let _ = CloseHandle(handle);
        }
    }
}

/// Todos los procesos que cuelgan de `root`, sin entrar en WebView2.
fn descendants(root: u32, processes: &[ProcessInfo]) -> Vec<u32> {
    let mut found = Vec::new();
    let mut queue = vec![root];
    while let Some(parent) = queue.pop() {
        for process in processes {
            if process.parent != parent || process.pid == root || found.contains(&process.pid) {
                continue;
            }
            if process.exe.eq_ignore_ascii_case("msedgewebview2.exe") {
                continue;
            }
            found.push(process.pid);
            queue.push(process.pid);
        }
    }
    found
}

fn snapshot() -> Vec<ProcessInfo> {
    let mut list = Vec::new();
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return list;
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut more = unsafe { Process32FirstW(snap, &mut entry) }.is_ok();
    while more {
        let len = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        list.push(ProcessInfo {
            pid: entry.th32ProcessID,
            parent: entry.th32ParentProcessID,
            exe: String::from_utf16_lossy(&entry.szExeFile[..len]),
        });
        more = unsafe { Process32NextW(snap, &mut entry) }.is_ok();
    }
    let _ = unsafe { CloseHandle(snap) };
    list
}

fn start_time(handle: HANDLE) -> Option<u64> {
    let mut created = FILETIME::default();
    let (mut exited, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    unsafe { GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) }.ok()?;
    Some((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, parent: u32, exe: &str) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent,
            exe: exe.into(),
        }
    }

    #[test]
    fn walks_the_tree_but_skips_webview() {
        let processes = [
            p(10, 1, "godconv.exe"),
            p(20, 10, "yt-dlp.exe"),
            p(21, 20, "ffmpeg.exe"),
            p(30, 10, "msedgewebview2.exe"),
            p(31, 30, "msedgewebview2.exe"),
            p(40, 10, "7z.exe"),
            p(50, 2, "explorer.exe"),
        ];
        let mut found = descendants(10, &processes);
        found.sort_unstable();
        assert_eq!(found, vec![20, 21, 40]);
    }

    #[test]
    fn closes_the_children_of_a_process() {
        // `cmd` espera a un `ping` de ~30 s; al cerrar el `ping`, `cmd` acaba al momento.
        let mut cmd = std::process::Command::new("cmd.exe")
            .args(["/c", "ping -n 30 127.0.0.1 >nul"])
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        let started = std::time::Instant::now();
        terminate_tree(cmd.id(), 0);
        cmd.wait().unwrap();
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }
}
