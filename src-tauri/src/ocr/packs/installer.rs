//! Instalación elevada de los paquetes y seguimiento de su registro.

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use crate::ocr;
use crate::ocr::packs::catalog::label_of;
use crate::ocr::packs::scripts::{
    encode_command, install_script, launcher_script, powershell_exe, WORKER_SCRIPT,
};
use crate::ocr::packs::status::{update_status, INSTALL_DIR};

/// Segundos que Windows Update puede repetir el mismo porcentaje de descarga. El primer
/// paquete pasa varios minutos "parado" mientras prepara cientos de MB, así que el margen es amplio.
pub(super) const STALL_SECS: u32 = 15 * 60;
/// Tope por paquete, avance o no.
pub(super) const PACK_LIMIT_SECS: u32 = 40 * 60;

/// Con un reinicio de actualizaciones pendiente, Windows Update suele aparcar las
/// descargas de componentes sin terminar nunca.
pub fn reboot_pending() -> bool {
    use std::os::windows::process::CommandExt;
    [
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending",
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired",
    ]
    .iter()
    .any(|key| {
        Command::new("reg.exe")
            .args(["query", key])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .is_ok_and(|out| out.status.success())
    })
}

pub(super) const ERROR_CANCELLED: i32 = 1223;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Default)]
struct LogState {
    began: bool,
    ended: bool,
    current: Option<String>,
    ok: Vec<String>,
    failed: Vec<(String, String)>,
    restart: bool,
    /// Descarga del paquete en curso.
    percent: Option<u32>,
    bytes: Option<(u64, u64)>,
    stalled: bool,
    cancelled: bool,
}

fn read_log(path: &Path) -> LogState {
    let mut state = LogState::default();
    let Ok(raw) = std::fs::read(path) else {
        return state;
    };
    let text = String::from_utf8_lossy(&raw);
    for line in text.lines() {
        let line = line.trim_start_matches('\u{feff}').trim();
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let (cap, msg) = rest.split_once(' ').unwrap_or((rest, ""));
        match word {
            "begin" => state.began = true,
            "end" => state.ended = true,
            "start" => {
                state.current = Some(cap.to_string());
                state.percent = None;
                state.bytes = None;
            }
            "progress" => state.percent = msg.trim().parse().ok(),
            "bytes" => {
                let mut nums = msg.split_whitespace().map(|n| n.parse::<u64>().ok());
                if let (Some(Some(got)), Some(Some(size))) = (nums.next(), nums.next()) {
                    state.bytes = Some((got, size));
                }
            }
            "ok" => state.ok.push(cap.to_string()),
            "fail" => state.failed.push((cap.to_string(), msg.to_string())),
            "restart" => state.restart = true,
            "stalled" => state.stalled = true,
            "cancelled" => state.cancelled = true,
            _ => {}
        }
    }
    state
}

pub(super) fn install_blocking(caps: &[&(&str, &str, &str)]) {
    let dir = std::env::temp_dir().join(format!("godconv-ocr-{}", uuid::Uuid::new_v4()));
    if let Err(err) = std::fs::create_dir_all(&dir) {
        update_status(|s| s.errors.push(prepare_err(&err)));
        return;
    }
    let log = dir.join("install.log");
    let ps1 = dir.join("install.ps1");
    let written = write_ps1(&ps1, &install_script(caps, &dir))
        .and_then(|_| write_ps1(&dir.join("worker.ps1"), WORKER_SCRIPT));
    if let Err(err) = written {
        update_status(|s| s.errors.push(prepare_err(&err)));
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    if let Ok(mut slot) = INSTALL_DIR.lock() {
        *slot = Some(dir.clone());
    }

    use std::os::windows::process::CommandExt;
    let child = Command::new(powershell_exe())
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
        ])
        .arg(encode_command(&launcher_script(&ps1)))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(err) => {
            update_status(|s| {
                s.errors.push(tr!(
                    "No se pudo abrir PowerShell: {err}",
                    "Could not open PowerShell: {err}"
                ))
            });
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
    };

    let started = Instant::now();
    // El script elevado se corta solo; esto es la red por si ni siquiera él responde.
    let limit = Duration::from_secs(u64::from(PACK_LIMIT_SECS) * caps.len() as u64 + 10 * 60);
    let mut pack: Option<String> = None;
    let mut pack_started = Instant::now();
    let code = loop {
        let state = read_log(&log);
        if state.current != pack {
            pack = state.current.clone();
            pack_started = Instant::now();
        }
        update_status(|s| {
            s.done = state.ok.len() + state.failed.len();
            s.current = state
                .current
                .as_deref()
                .filter(|_| !state.ended)
                .map(label_of);
            s.percent = state.percent;
            s.bytes_done = state.bytes.map(|(got, _)| got);
            s.bytes_total = state.bytes.map(|(_, size)| size);
            s.elapsed_secs = if pack.is_some() {
                pack_started.elapsed().as_secs()
            } else {
                0
            };
        });
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) => {}
            Err(_) => break None,
        }
        if started.elapsed() > limit {
            let _ = std::fs::write(dir.join("cancel"), b"1");
            let _ = child.kill();
            update_status(|s| {
                s.errors.push(
                    tr_str!(
                        "La instalación tardó demasiado y se canceló.",
                        "The installation took too long and was cancelled."
                    )
                    .into(),
                )
            });
            break None;
        }
        std::thread::sleep(Duration::from_millis(400));
    };
    if let Ok(mut slot) = INSTALL_DIR.lock() {
        *slot = None;
    }

    let state = read_log(&log);
    let installed_now = ocr::installed_languages();
    let reboot = state.stalled && reboot_pending();
    update_status(|s| {
        s.restart_needed = state.restart;
        s.stalled = state.stalled;
        s.cancelled |= state.cancelled;
        s.reboot_pending = reboot;
        s.percent = None;
        s.bytes_done = None;
        s.bytes_total = None;
        s.elapsed_secs = 0;
        s.done = s.total;
        for (_, cap, _) in caps {
            let visible = installed_now
                .iter()
                .any(|tag| tag.eq_ignore_ascii_case(cap))
                || state.ok.iter().any(|ok| ok.eq_ignore_ascii_case(cap));
            if visible {
                s.installed.push((*cap).to_string());
            } else {
                s.failed.push((*cap).to_string());
            }
        }
        if !state.began {
            if code == Some(ERROR_CANCELLED) {
                s.denied = true;
                s.errors.push(
                    tr_str!(
                        "No se concedieron los permisos de administrador.",
                        "Administrator permission was not granted."
                    )
                    .into(),
                );
            } else {
                s.errors.push(
                    tr_str!(
                        "El instalador de Windows no llegó a arrancar.",
                        "The Windows installer never started."
                    )
                    .into(),
                );
            }
        }
        for (cap, msg) in &state.failed {
            s.errors.push(format!(
                "{}: {}",
                label_of(cap),
                friendly_error(msg, reboot)
            ));
        }
        if state.began {
            let skipped: Vec<String> = s
                .failed
                .iter()
                .filter(|cap| {
                    !state
                        .failed
                        .iter()
                        .any(|(f, _)| f.eq_ignore_ascii_case(cap))
                })
                .map(|cap| label_of(cap))
                .collect();
            if !skipped.is_empty() {
                let skipped = skipped.join(", ");
                s.errors.push(tr!(
                    "No se llegó a instalar: {skipped}.",
                    "Never got installed: {skipped}."
                ));
            }
        }
    });
    let _ = std::fs::remove_dir_all(&dir);
}

fn prepare_err(err: &std::io::Error) -> String {
    tr!(
        "No se pudo preparar el instalador: {err}",
        "Could not prepare the installer: {err}"
    )
}

fn write_ps1(path: &Path, script: &str) -> std::io::Result<()> {
    // PowerShell 5 solo lee bien los .ps1 no ASCII si llevan BOM.
    let mut body = vec![0xEF, 0xBB, 0xBF];
    body.extend_from_slice(script.as_bytes());
    std::fs::write(path, body)
}

fn friendly_error(msg: &str, reboot_pending: bool) -> String {
    let mut words = msg.split_whitespace();
    match words.next() {
        Some("cancelled") => return tr_str!("cancelado.", "cancelled.").into(),
        Some("stalled") => {
            let at = words
                .next()
                .and_then(|p| p.parse::<i32>().ok())
                .filter(|p| *p >= 0)
                .map(|p| tr!(" en el {p}%", " at {p}%"))
                .unwrap_or_default();
            let mins = STALL_SECS / 60;
            return if reboot_pending {
                tr!(
                    "Windows Update dejó la descarga parada{at} durante {mins} min. Windows tiene actualizaciones \
                     pendientes de reinicio y hasta entonces no entrega componentes: reinicia el PC y vuelve a intentarlo.",
                    "Windows Update left the download stuck{at} for {mins} min. Windows has updates waiting for a \
                     restart and won't deliver components until then: restart the PC and try again."
                )
            } else {
                tr!(
                    "Windows Update dejó la descarga parada{at} durante {mins} min. Suele pasar mientras instala \
                     otras actualizaciones: prueba otra vez en un rato o tras reiniciar.",
                    "Windows Update left the download stuck{at} for {mins} min. This often happens while it \
                     installs other updates: try again in a while or after restarting."
                )
            };
        }
        _ => {}
    }
    let lower = msg.to_ascii_lowercase();
    if lower.contains("0x800f0954") || lower.contains("0x800f0950") {
        return tr_str!(
            "este equipo no puede descargar componentes de Windows Update (directiva de empresa/WSUS).",
            "this PC can't download components from Windows Update (company policy/WSUS)."
        )
        .into();
    }
    if lower.contains("0x80240438") || lower.contains("0x8024402c") || lower.contains("0x80072ee7")
    {
        return tr_str!(
            "no hay conexión con Windows Update.",
            "can't connect to Windows Update."
        )
        .into();
    }
    if msg.trim().is_empty() {
        return tr_str!(
            "Windows no dio detalles del fallo.",
            "Windows gave no details about the failure."
        )
        .into();
    }
    msg.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::super::catalog::PACKS;
    use super::super::scripts::{
        encode_command, install_script, launcher_script, powershell_exe, WORKER_SCRIPT,
    };
    use super::{friendly_error, read_log};

    #[test]
    fn explains_stalls_and_cancels() {
        assert!(friendly_error("stalled 48", true).contains("en el 48%"));
        assert!(friendly_error("stalled 48", true).contains("reinicia el PC"));
        assert!(!friendly_error("stalled -1", false).contains('%'));
        assert_eq!(friendly_error("cancelled -1", false), "cancelado.");
    }

    #[test]
    fn explains_stalls_and_cancels_in_english() {
        crate::i18n::tests::english();
        assert!(friendly_error("stalled 48", true).contains("stuck at 48%"));
        assert!(friendly_error("stalled 48", true).contains("restart the PC"));
        assert!(!friendly_error("stalled -1", false).contains('%'));
        assert_eq!(friendly_error("cancelled -1", false), "cancelled.");
        assert_eq!(
            friendly_error("Error 0x800f0954", false),
            "this PC can't download components from Windows Update (company policy/WSUS)."
        );
    }

    /// `cargo test scripts_parse -- --ignored`: valida la sintaxis sin lanzar UAC.
    #[test]
    #[ignore]
    fn scripts_parse_in_powershell() {
        let dir = std::env::temp_dir().join(format!("godconv ocr 'test {}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let caps: Vec<_> = PACKS.iter().take(3).collect();
        for (name, body) in [
            ("install.ps1", install_script(&caps, &dir)),
            ("worker.ps1", WORKER_SCRIPT.to_string()),
            ("launch.ps1", launcher_script(&dir.join("install.ps1"))),
        ] {
            let path = dir.join(name);
            let mut bytes = vec![0xEF, 0xBB, 0xBF];
            bytes.extend_from_slice(body.as_bytes());
            std::fs::write(&path, bytes).unwrap();
            let check = format!(
                "$e = $null; [void][System.Management.Automation.Language.Parser]::ParseFile('{}', [ref]$null, [ref]$e); \
                 if ($e) {{ $e | ForEach-Object {{ $_.ToString() }}; exit 1 }}",
                path.to_string_lossy().replace('\'', "''")
            );
            let out = std::process::Command::new(powershell_exe())
                .args(["-NoProfile", "-NonInteractive", "-Command", &check])
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{name}:\n{body}\n{}",
                String::from_utf8_lossy(&out.stdout)
            );
        }
        let encoded = std::process::Command::new(powershell_exe())
            .args(["-NoProfile", "-NonInteractive", "-EncodedCommand"])
            .arg(encode_command(
                "$x = 'ñ'; if ($x.Length -eq 1) { exit 7 } else { exit 1 }",
            ))
            .status()
            .unwrap();
        assert_eq!(encoded.code(), Some(7));
        if std::env::var_os("GODCONV_RUN_UNELEVATED").is_some() {
            // Sin permisos Add-WindowsCapability falla: comprueba el registro de fallos.
            let out = std::process::Command::new(powershell_exe())
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-File",
                ])
                .arg(dir.join("install.ps1"))
                .output()
                .unwrap();
            let state = read_log(&dir.join("install.log"));
            println!("exit {:?}", out.status.code());
            println!("ok {:?} failed {:?}", state.ok, state.failed);
            assert!(state.began && state.ended);
            assert_eq!(state.failed.len(), 3);

            std::fs::remove_file(dir.join("install.log")).unwrap();
            std::fs::write(dir.join("cancel"), b"1").unwrap();
            std::process::Command::new(powershell_exe())
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-File",
                ])
                .arg(dir.join("install.ps1"))
                .output()
                .unwrap();
            let state = read_log(&dir.join("install.log"));
            assert!(state.cancelled && state.ended && state.failed.is_empty());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_installer_log() {
        let dir = std::env::temp_dir().join(format!("godconv-ocr-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("install.log");
        std::fs::write(
            &log,
            "\u{feff}begin\nstart en-US\nok en-US\nstart de-DE\nfail de-DE Error 0x800f0954 algo\n",
        )
        .unwrap();
        let state = read_log(&log);
        assert!(state.began && !state.ended);
        assert_eq!(state.ok, ["en-US"]);
        assert_eq!(state.failed[0].0, "de-DE");
        assert_eq!(state.current.as_deref(), Some("de-DE"));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(encode_command("a"), "YQA=");
    }
}
