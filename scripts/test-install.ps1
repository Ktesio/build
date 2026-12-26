# Tests docs/static/install.ps1 against a fake release served from localhost.
# Windows only (CI: .github/workflows/install.yml). Run: pwsh scripts/test-install.ps1
$ErrorActionPreference = 'Stop'
$script = Join-Path $PSScriptRoot '..\docs\static\install.ps1'
$work = Join-Path ([IO.Path]::GetTempPath()) ("ktb-test-" + [Guid]::NewGuid())
$v = 'v9.9.9'
$name = "ktb-$v-x86_64-pc-windows-msvc"
$rel = Join-Path $work "rel\$v"
New-Item -ItemType Directory -Force -Path (Join-Path $rel $name) | Out-Null
# Any small exe stands in for ktb.exe; hostname.exe prints a line and exits.
Copy-Item "$env:SystemRoot\System32\HOSTNAME.EXE" (Join-Path $rel "$name\ktb.exe")
Compress-Archive -Path (Join-Path $rel $name) -DestinationPath (Join-Path $rel "$name.zip")
Remove-Item -Recurse (Join-Path $rel $name)
$hash = (Get-FileHash -Algorithm SHA256 (Join-Path $rel "$name.zip")).Hash.ToLower()
Set-Content -NoNewline -Path (Join-Path $rel 'SHA256SUMS') -Value "$hash  $name.zip`n"

$port = 8765
$server = Start-Process python -ArgumentList '-m', 'http.server', $port, '--bind', '127.0.0.1' -WorkingDirectory (Join-Path $work 'rel') -PassThru -WindowStyle Hidden
# Wait until the server answers; python can take a few seconds to start on a cold runner.
$up = $false
for ($i = 0; $i -lt 50 -and -not $up; $i++) {
  try { Invoke-WebRequest -UseBasicParsing -Uri "http://127.0.0.1:$port/$v/SHA256SUMS" | Out-Null; $up = $true }
  catch { Start-Sleep -Milliseconds 200 }
}
if (-not $up) { throw "the test server didn't start" }
$fails = 0
$savedPath = [Environment]::GetEnvironmentVariable('Path', 'User')

function Run($label, $wantOk) {
  $ok = $true
  $script:failure = ''
  try { Get-Content -Raw $script | Invoke-Expression } catch {
    $ok = $false
    $script:failure = $_.Exception.Message
    Write-Host "     $_"
  }
  if ($ok -eq $wantOk) { Write-Host "ok   $label" } else { Write-Host "FAIL $label (succeeded: $ok)"; $script:fails++ }
}
function Expect($label, $cond) {
  if ($cond) { Write-Host "ok   $label" } else { Write-Host "FAIL $label"; $script:fails++ }
}
function cargo { throw 'unexpected cargo fallback' }

# int-ahe0w9#ac2: fail the write to ktb.exe once, allowing a rollback to succeed.
function Test-ReplacementFailure {
  $exe = Join-Path $env:KTB_INSTALL_DIR 'ktb.exe'
  Set-Content -Path $exe -Value 'previous version'
  $before = (Get-FileHash $exe).Hash
  $script:failWrite = $true
  function Check-Write($destination) {
    if ($script:failWrite -and $destination -eq $exe) {
      $script:failWrite = $false
      throw 'simulated replacement failure'
    }
  }
  function Copy-Item($Path, $Destination) {
    Check-Write $Destination
    Microsoft.PowerShell.Management\Copy-Item $Path $Destination
  }
  function Move-Item($LiteralPath, $Destination, [switch]$Force) {
    Check-Write $Destination
    Microsoft.PowerShell.Management\Move-Item -LiteralPath $LiteralPath -Destination $Destination -Force:$Force
  }
  Run 'replacement fails' $false
  Expect 'failed at replacement' ($script:failure -match 'simulated replacement failure')
  Expect 'original remains at ktb.exe' ((Test-Path $exe) -and (Get-FileHash $exe).Hash -eq $before)
  Expect 'no temporary files left' (@(Get-ChildItem -Force $env:KTB_INSTALL_DIR).Count -eq 1)
}

# int-ahe0w9#ac1: refuse a managed PATH entry or destination before any request.
function Test-Managed($bin, $hint, [switch]$DestinationOnly) {
  $oldPath = $env:Path
  $oldDir = $env:KTB_INSTALL_DIR
  if (-not (Test-Path -LiteralPath $bin)) {
    New-Item -ItemType Directory -Force -Path $bin | Out-Null
  }
  $exe = Join-Path $bin 'ktb.exe'
  Set-Content -Path $exe -Value 'original'
  $script:requested = $false
  function Invoke-WebRequest { $script:requested = $true; throw 'unexpected download' }
  try {
    if ($DestinationOnly) { $env:KTB_INSTALL_DIR = $bin } else { $env:Path = "$bin;$oldPath" }
    Run "refuse $bin" $false
    Expect 'update hint' ($script:failure -match $hint)
    Expect 'no download' (-not $script:requested)
    Expect 'managed file preserved' ((Get-Content $exe) -eq 'original')
  } finally {
    $env:Path = $oldPath
    $env:KTB_INSTALL_DIR = $oldDir
  }
}

$savedData = $env:MISE_DATA_DIR
$savedEnvPath = $env:Path
# Strip any preinstalled GitHub CLI directory from PATH so default tests run without gh.
$noGhPath = (($env:Path -split ';') | Where-Object {
  $_ -and -not (Test-Path (Join-Path $_ 'gh.exe'))
}) -join ';'
$env:Path = $noGhPath
try {
  $env:KTB_DOWNLOAD_URL = "http://127.0.0.1:$port"
  $env:KTB_VERSION = $v
  $env:KTB_INSTALL_DIR = Join-Path $work 'bin'
  Run 'binary install' $true
  Expect 'ktb.exe in KTB_INSTALL_DIR' (Test-Path (Join-Path $work 'bin\ktb.exe'))
  Expect 'dir added to user PATH' (([Environment]::GetEnvironmentVariable('Path', 'User') -split ';') -contains (Join-Path $work 'bin'))

  Run 'reinstall over an existing ktb.exe' $true

  $env:KTB_VERSION = '9.9.9'
  Run 'version without v' $true

  Test-ReplacementFailure
  $env:MISE_DATA_DIR = "$work\tool data\"
  Test-Managed "$work\mise\installs\github-ktesio-build\1.0" 'mise install'
  Test-Managed "$work\mise\shims" 'mise install'
  Test-Managed "$work\TOOL DATA\installs\cargo-ktesio-build\1.0\bin" 'mise install'
  Test-Managed "$work\tool data\shims" 'mise install'
  Test-Managed "$work\other\shims" 'version manager'
  Test-Managed "$work\tool data\installs\github-ktesio-build\1.0" 'mise install' -DestinationOnly

  # int-ahe0w9#ac1: junctions can hide the pin or the entire shims folder.
  $pin = "$work\mise\installs\github-ktesio-build\1.0"
  New-Item -ItemType Junction -Path "$work\pin-alias" -Target $pin | Out-Null
  New-Item -ItemType Junction -Path "$work\second-alias" -Target "$work\pin-alias" | Out-Null
  New-Item -ItemType Junction -Path "$work\shim-alias" -Target "$work\tool data\shims" | Out-Null
  try {
    Test-Managed "$work\pin-alias" 'mise install'
    Test-Managed "$work\second-alias\bin" 'mise install' -DestinationOnly
    Test-Managed "$work\shim-alias" 'mise install' -DestinationOnly
  } finally {
    foreach ($aliasDir in 'second-alias', 'pin-alias', 'shim-alias') {
      [IO.Directory]::Delete("$work\$aliasDir")
    }
  }

  Set-Content -NoNewline -Path (Join-Path $rel 'SHA256SUMS') -Value "$('0' * 64)  $name.zip`n"
  Remove-Item -Recurse (Join-Path $work 'bin')
  $env:KTB_VERSION = $v
  Run 'checksum mismatch stops' $false
  Expect 'nothing installed on mismatch' (-not (Test-Path (Join-Path $work 'bin\ktb.exe')))

  $env:KTB_INSTALL_METHOD = 'binary'
  $env:KTB_VERSION = 'v0.0.0'
  Run 'missing release with --method binary fails' $false

  # int-tgaz61#ac2: optional gh attestation verify and KTB_REQUIRE_PROVENANCE=1.
  Set-Content -NoNewline -Path (Join-Path $rel 'SHA256SUMS') -Value "$hash  $name.zip`n"
  Set-Content -NoNewline -Path (Join-Path $rel 'provenance.jsonl') -Value "{`"bundle`":true}`n"
  $env:KTB_VERSION = $v
  $env:KTB_INSTALL_METHOD = 'binary'
  Remove-Item -Recurse -Force (Join-Path $work 'bin') -ErrorAction SilentlyContinue

  $env:KTB_REQUIRE_PROVENANCE = '1'
  Run 'KTB_REQUIRE_PROVENANCE=1 without gh fails closed' $false
  Expect 'missing gh diagnostic' ($script:failure -match 'gh CLI is required')
  Expect 'nothing installed without gh' (-not (Test-Path (Join-Path $work 'bin\ktb.exe')))

  $ghOkDir = Join-Path $work 'gh-ok'
  $ghFailDir = Join-Path $work 'gh-fail'
  $ghLog = Join-Path $work 'gh-calls.txt'
  New-Item -ItemType Directory -Force -Path $ghOkDir, $ghFailDir | Out-Null
  Set-Content -Path (Join-Path $ghOkDir 'gh.cmd') -Value "@echo off`r`necho gh %*>>`"$ghLog`"`r`nexit /b 0`r`n"
  Set-Content -Path (Join-Path $ghFailDir 'gh.cmd') -Value "@echo off`r`necho gh %*>>`"$ghLog`"`r`nexit /b 1`r`n"

  $env:Path = "$ghOkDir;$noGhPath"
  Run 'gh present and attestation valid installs' $true
  $ghCalls = Get-Content -Raw $ghLog
  Expect 'gh verify invoked with repo/workflow/bundle' ($ghCalls -match 'attestation verify .* --repo Ktesio/build --signer-workflow Ktesio/build/.github/workflows/release\.yml --source-ref refs/heads/main --bundle ')
  Expect 'ktb.exe installed after gh verify' (Test-Path (Join-Path $work 'bin\ktb.exe'))

  Remove-Item -Recurse -Force (Join-Path $work 'bin') -ErrorAction SilentlyContinue
  Remove-Item -Force $ghLog -ErrorAction SilentlyContinue
  $env:KTB_REQUIRE_PROVENANCE = '0'
  $env:Path = "$ghFailDir;$noGhPath"
  Run 'gh present and attestation invalid fails closed' $false
  Expect 'provenance failure diagnostic' ($script:failure -match 'release provenance verification failed')
  $ghFailCalls = Get-Content -Raw $ghLog
  Expect 'fallback to tag ref attempted' ($ghFailCalls -match "--source-ref refs/tags/$v")
  Expect 'nothing installed on failed provenance' (-not (Test-Path (Join-Path $work 'bin\ktb.exe')))
} finally {
  $env:Path = $savedEnvPath
  $env:MISE_DATA_DIR = $savedData
  [Environment]::SetEnvironmentVariable('Path', $savedPath, 'User')
  Stop-Process -Id $server.Id -ErrorAction SilentlyContinue
  Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
  foreach ($k in 'KTB_DOWNLOAD_URL', 'KTB_VERSION', 'KTB_INSTALL_DIR', 'KTB_INSTALL_METHOD', 'KTB_REQUIRE_PROVENANCE') { Remove-Item "env:$k" -ErrorAction SilentlyContinue }
}
if ($fails) { Write-Host "$fails failed"; exit 1 }
Write-Host "all install tests passed (PowerShell $($PSVersionTable.PSVersion))"
# The stand-in ktb.exe exits nonzero, and CI's shell would report that $LASTEXITCODE.
exit 0
