//! Scripts de PowerShell del instalador (lanzador UAC, instalador elevado y worker).

use std::path::{Path, PathBuf};

use crate::ocr::packs::installer::{ERROR_CANCELLED, PACK_LIMIT_SECS, STALL_SECS};
use base64::Engine;

pub(super) fn powershell_exe() -> PathBuf {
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
pub(super) const WORKER_SCRIPT: &str = r#"param([string]$Name, [string]$Out)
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
pub(super) fn install_script(caps: &[&(&str, &str, &str)], dir: &Path) -> String {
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
    Say ("fail $tag {undelivered} " + $res.Split(' ')[1] + ")")
  }} elseif ($res -like 'error *') {{
    Say ("fail $tag " + $res.Substring(6))
  }} else {{
    Say "fail $tag {no_result}"
  }}
}}
Say 'end'
"#,
        dir = ps_quote(&dir.to_string_lossy()),
        exe = ps_quote(&powershell_exe().to_string_lossy()),
        stall = STALL_SECS,
        limit = PACK_LIMIT_SECS,
        // Textos que acaban en los errores que ve el usuario; sin `"`, `$` ni comillas
        // invertidas, que PowerShell interpretaría dentro de la cadena.
        undelivered = tr_str!(
            "Windows Update no entregó el paquete (estado:",
            "Windows Update did not deliver the package (state:"
        ),
        no_result = tr_str!(
            "El instalador terminó sin dar resultado.",
            "The installer finished without a result."
        ),
    )
}

/// Lanza el aviso de permisos de Windows (UAC) y espera al instalador elevado.
pub(super) fn launcher_script(ps1: &Path) -> String {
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

pub(super) fn encode_command(script: &str) -> String {
    let utf16: Vec<u8> = script
        .encode_utf16()
        .flat_map(|unit| unit.to_le_bytes())
        .collect();
    base64::engine::general_purpose::STANDARD.encode(utf16)
}
