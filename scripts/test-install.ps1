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
  try { Get-Content -Raw $script | Invoke-Expression } catch { $ok = $false; Write-Host "     $_" }
  if ($ok -eq $wantOk) { Write-Host "ok   $label" } else { Write-Host "FAIL $label (succeeded: $ok)"; $script:fails++ }
}
function Expect($label, $cond) {
  if ($cond) { Write-Host "ok   $label" } else { Write-Host "FAIL $label"; $script:fails++ }
}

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

  Set-Content -NoNewline -Path (Join-Path $rel 'SHA256SUMS') -Value "$('0' * 64)  $name.zip`n"
  Remove-Item -Recurse (Join-Path $work 'bin')
  $env:KTB_VERSION = $v
  Run 'checksum mismatch stops' $false
  Expect 'nothing installed on mismatch' (-not (Test-Path (Join-Path $work 'bin\ktb.exe')))

  $env:KTB_INSTALL_METHOD = 'binary'
  $env:KTB_VERSION = 'v0.0.0'
  Run 'missing release with --method binary fails' $false
} finally {
  [Environment]::SetEnvironmentVariable('Path', $savedPath, 'User')
  Stop-Process -Id $server.Id -ErrorAction SilentlyContinue
  Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
  foreach ($k in 'KTB_DOWNLOAD_URL', 'KTB_VERSION', 'KTB_INSTALL_DIR', 'KTB_INSTALL_METHOD') { Remove-Item "env:$k" -ErrorAction SilentlyContinue }
}
if ($fails) { Write-Host "$fails failed"; exit 1 }
Write-Host "all install tests passed (PowerShell $($PSVersionTable.PSVersion))"
# The stand-in ktb.exe exits nonzero, and CI's shell would report that $LASTEXITCODE.
exit 0
