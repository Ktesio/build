# scripts/check-release.sh for Windows: installs a published release with the
# script build.ktesio.dev serves, and updates to it from the release before.
#   pwsh scripts/check-release.ps1 VERSION [PREVIOUS]
# CHECK_RELEASE_TREE: as in check-release.sh, for smoke.ps1.
# It changes the user's PATH and installs for them: run it on a CI runner.
param([Parameter(Mandatory)][string]$Version, [string]$Previous)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$Version = $Version.TrimStart('v'); $Previous = $Previous.TrimStart('v')
$env:KTB_INSTALL_METHOD = 'binary'
$env:KTESIO_NO_UPDATE_CHECK = '1'
$exe = Join-Path $env:LOCALAPPDATA 'Programs\ktb\ktb.exe'
$smoke = Join-Path $PSScriptRoot 'smoke.ps1'
if ($env:CHECK_RELEASE_TREE) {
  $own = Join-Path $env:CHECK_RELEASE_TREE 'scripts/smoke.ps1'
  if (Test-Path $own) { $smoke = $own }
}
$wait = if ($env:CHECK_RELEASE_WAIT) { [int]$env:CHECK_RELEASE_WAIT } else { 60 }

function Install-Ktb { Invoke-RestMethod https://build.ktesio.dev/install.ps1 | Invoke-Expression }
# Reach VERSION WHAT SCRIPT: run SCRIPT until the installed ktb is VERSION, 5
# times a minute apart: an index can lag a new release by a few minutes. A
# SCRIPT that installs it and still fails is no lag.
function Reach($want, $what, $do) {
  Write-Host "== $what"
  foreach ($n in 1..5) {
    $err = ''
    try { & $do | Out-Host } catch { $err = "$_" }
    $said = if (Test-Path $exe) { & $exe --version } else { 'nothing' }
    if ($said -eq "ktb $want") {
      if ($err) { throw "${what}: installed $said and then failed: $err" }
      Write-Host "ok   ${what}: $said at $exe"
      return
    }
    $why = "left $said, not ktb $want. $err"
    if ($n -lt 5) { Write-Host "try ${n}: $why"; Start-Sleep $wait }
  }
  throw "${what}: $why"
}

try {
  if ($Previous) {
    $env:KTB_VERSION = "v$Previous"
    Reach $Previous "install v$Previous" { Install-Ktb }
    $env:KTB_VERSION = $null
    Reach $Version "ktb update from v$Previous" {
      & $exe update
      if ($LASTEXITCODE -ne 0) { throw "exit $LASTEXITCODE" }
    }
    Remove-Item $exe
  }
  # Only the exact version installs a pre-release.
  $env:KTB_VERSION = if ($Version.Contains('-')) { "v$Version" } else { $null }
  Reach $Version 'install' { Install-Ktb }
  Write-Host "== smoke test of $exe with $smoke"
  & $smoke $exe
} catch {
  # An annotation on the workflow run.
  Write-Host "::error title=Release check: v$Version through install.ps1::$("$_" -replace "`r?`n", ' ')"
  exit 1
}
