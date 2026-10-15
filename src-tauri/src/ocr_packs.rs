//! Paquetes de OCR de Windows ("Language.OCR~~~xx-XX~0.0.1.0"): cuáles faltan
//! y su instalación con permisos de administrador desde la propia app.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::pgs_ocr;
use crate::probe::{ext_of, is_video_path, probe_tracks};

/// Lo que Windows Update ofrece como paquete OCR: `(idioma BCP-47, capacidad, nombre)`.
const PACKS: &[(&str, &str, &str)] = &[
    ("ar", "ar-SA", "Árabe"),
    ("bg", "bg-BG", "Búlgaro"),
    ("bs", "bs-LATN-BA", "Bosnio"),
    ("cs", "cs-CZ", "Checo"),
    ("da", "da-DK", "Danés"),
    ("de", "de-DE", "Alemán"),
    ("el", "el-GR", "Griego"),
    ("en", "en-US", "Inglés"),
    ("es", "es-ES", "Español"),
    ("fi", "fi-FI", "Finés"),
    ("fr", "fr-FR", "Francés"),
    ("hr", "hr-HR", "Croata"),
    ("hu", "hu-HU", "Húngaro"),
    ("it", "it-IT", "Italiano"),
    ("ja", "ja-JP", "Japonés"),
    ("ko", "ko-KR", "Coreano"),
    ("nb", "nb-NO", "Noruego"),
    ("nl", "nl-NL", "Neerlandés"),
    ("pl", "pl-PL", "Polaco"),
    ("pt", "pt-PT", "Portugués"),
    ("ro", "ro-RO", "Rumano"),
    ("ru", "ru-RU", "Ruso"),
    ("sk", "sk-SK", "Eslovaco"),
    ("sl", "sl-SI", "Esloveno"),
    ("sr-Latn", "sr-LATN-RS", "Serbio"),
    ("sv", "sv-SE", "Sueco"),
    ("tr", "tr-TR", "Turco"),
    ("zh-Hans", "zh-CN", "Chino"),
];

/// Idioma que se ofrece cuando el subtítulo no dice el suyo y no hay ningún OCR.
const FALLBACK_LANG: &str = "es";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub struct OcrPackOffer {
    pub capability: String,
    pub language: String,
    pub label: String,
}

fn pack_for(bcp47: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    let primary = bcp47.split('-').next().unwrap_or("").to_ascii_lowercase();
    PACKS
        .iter()
        .find(|(lang, _, _)| lang.eq_ignore_ascii_case(bcp47))
        .or_else(|| PACKS.iter().find(|(lang, _, _)| *lang == primary))
}

pub fn is_installable(bcp47: &str) -> bool {
    pack_for(bcp47).is_some()
}

/// Paquetes que harían falta para leer esos idiomas (`None` = pista sin idioma).
pub fn offers_for(langs: &[Option<String>], installed: &[String]) -> Vec<OcrPackOffer> {
    let mut out = BTreeSet::new();
    for lang in langs {
        let lang = match lang {
            Some(lang) => lang.as_str(),
            // Sin idioma declarado vale cualquier reconocedor latino ya instalado.
            None if installed.is_empty() => FALLBACK_LANG,
            None => continue,
        };
        if pgs_ocr::has_engine_for(lang, installed) {
            continue;
        }
        if let Some((language, capability, label)) = pack_for(lang) {
            out.insert(OcrPackOffer {
                capability: (*capability).into(),
                language: (*language).into(),
                label: (*label).into(),
            });
        }
    }
    out.into_iter().collect()
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OcrInstallStatus {
    pub running: bool,
    pub finished: bool,
    pub total: usize,
    pub done: usize,
    pub current: Option<String>,
    /// Capacidades que quedaron instaladas.
    pub installed: Vec<String>,
    /// Capacidades que no se pudieron instalar.
    pub failed: Vec<String>,
    pub errors: Vec<String>,
    /// El usuario rechazó el aviso de permisos de Windows.
    pub denied: bool,
    pub restart_needed: bool,
    /// Descarga del paquete en curso según Windows Update (0–100).
    pub percent: Option<u32>,
    /// Bytes que Windows Update lleva bajados / en total para el paquete en curso.
    pub bytes_done: Option<u64>,
    pub bytes_total: Option<u64>,
    /// Segundos que lleva el paquete en curso.
    pub elapsed_secs: u64,
    /// Windows Update dejó de avanzar y se abortó.
    pub stalled: bool,
    pub cancelled: bool,
    pub reboot_pending: bool,
}

static STATUS: Mutex<Option<OcrInstallStatus>> = Mutex::new(None);
/// Carpeta del instalador en marcha; ahí se deja el aviso de cancelación.
static INSTALL_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Segundos que Windows Update puede repetir el mismo porcentaje de descarga. El primer
/// paquete pasa varios minutos "parado" mientras prepara cientos de MB, así que el margen es amplio.
const STALL_SECS: u32 = 15 * 60;
/// Tope por paquete, avance o no.
const PACK_LIMIT_SECS: u32 = 40 * 60;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrPrecheck {
    pub reboot_pending: bool,
}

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

#[tauri::command]
pub async fn ocr_packs_precheck() -> OcrPrecheck {
    OcrPrecheck {
        reboot_pending: tauri::async_runtime::spawn_blocking(reboot_pending)
            .await
            .unwrap_or(false),
    }
}

#[tauri::command]
pub fn ocr_packs_cancel() -> Result<(), String> {
    let dir = INSTALL_DIR.lock().ok().and_then(|dir| dir.clone());
    let Some(dir) = dir else {
        return Ok(());
    };
    update_status(|s| s.cancelled = true);
    std::fs::write(dir.join("cancel"), b"1").map_err(|err| format!("No se pudo cancelar: {err}"))
}

fn update_status(f: impl FnOnce(&mut OcrInstallStatus)) {
    if let Ok(mut slot) = STATUS.lock() {
        f(slot.get_or_insert_with(OcrInstallStatus::default));
    }
}

fn current_status() -> OcrInstallStatus {
    STATUS
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
        .unwrap_or_default()
}

#[tauri::command]
pub fn ocr_packs_status() -> OcrInstallStatus {
    current_status()
}

#[tauri::command]
pub async fn ocr_packs_install(app: AppHandle, capabilities: Vec<String>) -> Result<(), String> {
    let mut caps: Vec<&'static (&str, &str, &str)> = Vec::new();
    for cap in &capabilities {
        let pack = PACKS
            .iter()
            .find(|(_, c, _)| c.eq_ignore_ascii_case(cap))
            .ok_or_else(|| format!("Windows no ofrece OCR para «{cap}»."))?;
        if !caps.contains(&pack) {
            caps.push(pack);
        }
    }
    if caps.is_empty() {
        return Err("No hay paquetes que instalar.".into());
    }
    {
        let mut slot = STATUS.lock().map_err(|_| "Estado interno bloqueado")?;
        if slot.as_ref().is_some_and(|s| s.running) {
            return Err("Ya se están instalando paquetes de OCR.".into());
        }
        *slot = Some(OcrInstallStatus {
            running: true,
            total: caps.len(),
            ..Default::default()
        });
    }
    tauri::async_runtime::spawn(async move {
        let outcome = tauri::async_runtime::spawn_blocking(move || install_blocking(&caps)).await;
        if let Err(err) = outcome {
            update_status(|s| s.errors.push(format!("El instalador se interrumpió: {err}")));
        }
        update_status(|s| {
            s.running = false;
            s.finished = true;
            s.current = None;
        });
        crate::downloads::after_ocr_install(&app, &current_status()).await;
    });
    Ok(())
}

/// Para la pestaña de conversión: paquetes que faltan para los PGS de esos archivos.
#[tauri::command]
pub async fn ocr_packs_for_files(
    app: AppHandle,
    paths: Vec<String>,
) -> Result<Vec<OcrPackOffer>, String> {
    let mut langs = Vec::new();
    for path in &paths {
        langs.push(bitmap_sub_language(&app, path).await);
    }
    let installed = tauri::async_runtime::spawn_blocking(pgs_ocr::installed_languages)
        .await
        .unwrap_or_default();
    Ok(offers_for(&langs, &installed))
}

/// Idioma (BCP-47) del subtítulo de imagen que se convertiría de este archivo.
pub async fn bitmap_sub_language(app: &AppHandle, path: &str) -> Option<String> {
    let p = Path::new(path);
    if is_video_path(p) || matches!(ext_of(p).as_str(), "mks" | "mka") {
        if let Ok(probed) = probe_tracks(app, path).await {
            let first = probed.tracks.iter().find(|t| t.kind == "subtitle")?;
            return first.language.as_deref().and_then(pgs_ocr::bcp47_for_iso).map(Into::into);
        }
    }
    pgs_ocr::language_from_hint(path)
        .and_then(pgs_ocr::bcp47_for_iso)
        .map(Into::into)
}

const ERROR_CANCELLED: i32 = 1223;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn powershell_exe() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(|root| {
            PathBuf::from(root)
                .join("System32")
                .join("WindowsPowerShell")
                .join("v1.0")
                .join("powershell.exe")
        })
        .filter(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from("powershell.exe"))
}

fn ps_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// Instala un paquete; corre en su propio proceso para poder matarlo si Windows Update se atasca.
const WORKER_SCRIPT: &str = r#"param([string]$Name, [string]$Out)
$ProgressPreference = 'SilentlyContinue'
try {
  $r = Add-WindowsCapability -Online -Name $Name -ErrorAction Stop
  $state = (Get-WindowsCapability -Online -Name $Name -ErrorAction Stop).State
  $line = "ok $state"
  if ($r.RestartNeeded) { $line += ' restart' }
} catch {
  $line = 'error ' + ($_.Exception.Message -replace '\s+', ' ')
}
Set-Content -LiteralPath $Out -Value $line -Encoding UTF8
"#;

/// Script elevado: instala paquete a paquete, sigue la descarga en CBS.log y aborta
/// si Windows Update deja de avanzar o si la app pide cancelar.
fn install_script(caps: &[&(&str, &str, &str)], dir: &Path) -> String {
    let list = caps
        .iter()
        .map(|(_, cap, _)| ps_quote(cap))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"$ErrorActionPreference = 'Continue'
$ProgressPreference = 'SilentlyContinue'
$dir = {dir}
$ps = {exe}
$log = Join-Path $dir 'install.log'
$cancel = Join-Path $dir 'cancel'
$worker = Join-Path $dir 'worker.ps1'
$cbs = Join-Path $env:windir 'Logs\CBS\CBS.log'
$dlRx = 'DownloadProgress: \[(\d+) / 100\]'
$byRx = 'Downloading update \((\d+) of (\d+) bytes\)'
function Say([string]$m) {{ Add-Content -LiteralPath $log -Value $m -Encoding UTF8 }}
Say 'begin'
foreach ($tag in @({list})) {{
  if (Test-Path -LiteralPath $cancel) {{ Say 'cancelled'; break }}
  $name = "Language.OCR~~~$tag~0.0.1.0"
  $out = Join-Path $dir "result-$tag.txt"
  Say "start $tag"
  $since = Get-Date -Format 'yyyy-MM-dd HH:mm:ss'
  $began = Get-Date
  $proc = Start-Process -FilePath $ps -WindowStyle Hidden -PassThru -ArgumentList ('-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "' + $worker + '" -Name "' + $name + '" -Out "' + $out + '"')
  $key = $null; $changed = Get-Date; $pct = -1; $mb = -1; $abort = $null
  while (-not $proc.HasExited) {{
    Start-Sleep -Seconds 2
    if (Test-Path -LiteralPath $cancel) {{ $abort = 'cancelled'; break }}
    $lines = @()
    try {{ $lines = @(Get-Content -LiteralPath $cbs -Tail 40 -ErrorAction Stop | Where-Object {{ $_.Length -ge 19 -and $_.Substring(0, 19) -ge $since }}) }} catch {{ }}
    $now = $null
    $spinning = $false
    if ($lines.Count -gt 0) {{
      $last = $lines[-1]
      if ($last -match $dlRx) {{ $now = 'dl' + $Matches[1] }} else {{ $now = $last }}
      # Atasco = Windows Update repite el mismo porcentaje sin parar. Si CBS.log calla
      # (lo escribe con búfer mientras instala) no se cuenta.
      $spinning = ($last -match $dlRx) -and ($last.Substring(0, 19) -ge (Get-Date).AddSeconds(-30).ToString('yyyy-MM-dd HH:mm:ss'))
      $dl = @($lines | Where-Object {{ $_ -match $dlRx }})
      if ($dl.Count -gt 0 -and $dl[-1] -match $dlRx) {{
        $p = [int]$Matches[1]
        if ($p -ne $pct) {{ $pct = $p; Say "progress $tag $pct" }}
      }}
      $by = @($lines | Where-Object {{ $_ -match $byRx }})
      if ($by.Count -gt 0 -and $by[-1] -match $byRx) {{
        $got = [int64]$Matches[1]; $size = [int64]$Matches[2]
        if ($size -gt 0 -and [int]($got / 1MB) -ne $mb) {{ $mb = [int]($got / 1MB); Say "bytes $tag $got $size" }}
      }}
    }}
    if ($now -ne $key -or -not $spinning) {{ $key = $now; $changed = Get-Date }}
    if (((Get-Date) - $changed).TotalSeconds -ge {stall}) {{ $abort = 'stalled'; break }}
    if (((Get-Date) - $began).TotalSeconds -ge {limit}) {{ $abort = 'stalled'; break }}
  }}
  if ($abort) {{
    try {{ $proc.Kill() }} catch {{ }}
    Get-Process -Name DismHost -ErrorAction SilentlyContinue | Where-Object {{ $_.StartTime -ge $began }} | Stop-Process -Force -ErrorAction SilentlyContinue
    Say "fail $tag $abort $pct"
    Say $abort
    break
  }}
  $res = ''
  if (Test-Path -LiteralPath $out) {{ $res = "$(Get-Content -LiteralPath $out -Raw -Encoding UTF8)".Trim() }}
  if ($res -like 'ok Installed*') {{
    Say "ok $tag"
    if ($res -like '*restart*') {{ Say "restart $tag" }}
  }} elseif ($res -like 'ok *') {{
    Say ("fail $tag Windows Update no entregó el paquete (estado: " + $res.Split(' ')[1] + ")")
  }} elseif ($res -like 'error *') {{
    Say ("fail $tag " + $res.Substring(6))
  }} else {{
    Say "fail $tag El instalador terminó sin dar resultado."
  }}
}}
Say 'end'
"#,
        dir = ps_quote(&dir.to_string_lossy()),
        exe = ps_quote(&powershell_exe().to_string_lossy()),
        stall = STALL_SECS,
        limit = PACK_LIMIT_SECS,
    )
}

/// Lanza el aviso de permisos de Windows (UAC) y espera al instalador elevado.
fn launcher_script(ps1: &Path) -> String {
    let exe = powershell_exe();
    let inner = format!(
        "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"{}\"",
        ps1.to_string_lossy()
    );
    format!(
        r#"$ErrorActionPreference = 'Stop'
try {{
  $p = Start-Process -FilePath {exe} -Verb RunAs -WindowStyle Hidden -Wait -PassThru -ArgumentList {inner}
  exit $p.ExitCode
}} catch {{
  exit {ERROR_CANCELLED}
}}
"#,
        exe = ps_quote(&exe.to_string_lossy()),
        inner = ps_quote(&inner),
    )
}

fn encode_command(script: &str) -> String {
    let utf16: Vec<u8> = script
        .encode_utf16()
        .flat_map(|unit| unit.to_le_bytes())
        .collect();
    base64::engine::general_purpose::STANDARD.encode(utf16)
}

fn label_of(cap: &str) -> String {
    PACKS
        .iter()
        .find(|(_, c, _)| c.eq_ignore_ascii_case(cap))
        .map(|(_, _, label)| (*label).to_string())
        .unwrap_or_else(|| cap.to_string())
}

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

fn install_blocking(caps: &[&(&str, &str, &str)]) {
    let dir = std::env::temp_dir().join(format!("godconv-ocr-{}", uuid::Uuid::new_v4()));
    if let Err(err) = std::fs::create_dir_all(&dir) {
        update_status(|s| s.errors.push(format!("No se pudo preparar el instalador: {err}")));
        return;
    }
    let log = dir.join("install.log");
    let ps1 = dir.join("install.ps1");
    let written = write_ps1(&ps1, &install_script(caps, &dir))
        .and_then(|_| write_ps1(&dir.join("worker.ps1"), WORKER_SCRIPT));
    if let Err(err) = written {
        update_status(|s| s.errors.push(format!("No se pudo preparar el instalador: {err}")));
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    if let Ok(mut slot) = INSTALL_DIR.lock() {
        *slot = Some(dir.clone());
    }

    use std::os::windows::process::CommandExt;
    let child = Command::new(powershell_exe())
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand"])
        .arg(encode_command(&launcher_script(&ps1)))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(err) => {
            update_status(|s| s.errors.push(format!("No se pudo abrir PowerShell: {err}")));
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
            s.current = state.current.as_deref().filter(|_| !state.ended).map(label_of);
            s.percent = state.percent;
            s.bytes_done = state.bytes.map(|(got, _)| got);
            s.bytes_total = state.bytes.map(|(_, size)| size);
            s.elapsed_secs = if pack.is_some() { pack_started.elapsed().as_secs() } else { 0 };
        });
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) => {}
            Err(_) => break None,
        }
        if started.elapsed() > limit {
            let _ = std::fs::write(dir.join("cancel"), b"1");
            let _ = child.kill();
            update_status(|s| s.errors.push("La instalación tardó demasiado y se canceló.".into()));
            break None;
        }
        std::thread::sleep(Duration::from_millis(400));
    };
    if let Ok(mut slot) = INSTALL_DIR.lock() {
        *slot = None;
    }

    let state = read_log(&log);
    let installed_now = pgs_ocr::installed_languages();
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
            let visible = installed_now.iter().any(|tag| tag.eq_ignore_ascii_case(cap))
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
                s.errors.push("No se concedieron los permisos de administrador.".into());
            } else {
                s.errors.push("El instalador de Windows no llegó a arrancar.".into());
            }
        }
        for (cap, msg) in &state.failed {
            s.errors.push(format!("{}: {}", label_of(cap), friendly_error(msg, reboot)));
        }
        if state.began {
            let skipped: Vec<String> = s
                .failed
                .iter()
                .filter(|cap| !state.failed.iter().any(|(f, _)| f.eq_ignore_ascii_case(cap)))
                .map(|cap| label_of(cap))
                .collect();
            if !skipped.is_empty() {
                s.errors.push(format!("No se llegó a instalar: {}.", skipped.join(", ")));
            }
        }
    });
    let _ = std::fs::remove_dir_all(&dir);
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
        Some("cancelled") => return "cancelado.".into(),
        Some("stalled") => {
            let at = words
                .next()
                .and_then(|p| p.parse::<i32>().ok())
                .filter(|p| *p >= 0)
                .map(|p| format!(" en el {p}%"))
                .unwrap_or_default();
            let mins = STALL_SECS / 60;
            return if reboot_pending {
                format!(
                    "Windows Update dejó la descarga parada{at} durante {mins} min. Windows tiene actualizaciones \
                     pendientes de reinicio y hasta entonces no entrega componentes: reinicia el PC y vuelve a intentarlo."
                )
            } else {
                format!(
                    "Windows Update dejó la descarga parada{at} durante {mins} min. Suele pasar mientras instala \
                     otras actualizaciones: prueba otra vez en un rato o tras reiniciar."
                )
            };
        }
        _ => {}
    }
    let lower = msg.to_ascii_lowercase();
    if lower.contains("0x800f0954") || lower.contains("0x800f0950") {
        return "este equipo no puede descargar componentes de Windows Update (directiva de empresa/WSUS)."
            .into();
    }
    if lower.contains("0x80240438") || lower.contains("0x8024402c") || lower.contains("0x80072ee7") {
        return "no hay conexión con Windows Update.".into();
    }
    if msg.trim().is_empty() {
        return "Windows no dio detalles del fallo.".into();
    }
    msg.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::{
        encode_command, friendly_error, install_script, launcher_script, offers_for, powershell_exe,
        read_log, PACKS, WORKER_SCRIPT,
    };

    #[test]
    fn explains_stalls_and_cancels() {
        assert!(friendly_error("stalled 48", true).contains("en el 48%"));
        assert!(friendly_error("stalled 48", true).contains("reinicia el PC"));
        assert!(!friendly_error("stalled -1", false).contains('%'));
        assert_eq!(friendly_error("cancelled -1", false), "cancelado.");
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
            .arg(encode_command("$x = 'ñ'; if ($x.Length -eq 1) { exit 7 } else { exit 1 }"))
            .status()
            .unwrap();
        assert_eq!(encoded.code(), Some(7));
        if std::env::var_os("GODCONV_RUN_UNELEVATED").is_some() {
            // Sin permisos Add-WindowsCapability falla: comprueba el registro de fallos.
            let out = std::process::Command::new(powershell_exe())
                .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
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
                .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
                .arg(dir.join("install.ps1"))
                .output()
                .unwrap();
            let state = read_log(&dir.join("install.log"));
            assert!(state.cancelled && state.ended && state.failed.is_empty());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn offers_only_missing_installable_packs() {
        let installed = vec!["es-ES".to_string()];
        let langs = vec![
            Some("en".to_string()),
            Some("es".to_string()),
            Some("hi".to_string()),
            Some("de".to_string()),
            Some("en".to_string()),
            None,
        ];
        let caps: Vec<String> = offers_for(&langs, &installed)
            .into_iter()
            .map(|o| o.capability)
            .collect();
        assert_eq!(caps, ["de-DE", "en-US"]);
        assert_eq!(offers_for(&[None], &[])[0].capability, "es-ES");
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
