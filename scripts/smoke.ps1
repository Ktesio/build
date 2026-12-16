# scripts/smoke.sh for Windows: the main commands of a built ktb.exe in a
# throwaway repo, on the release binary before it is uploaded and on every pull
# request. Run: pwsh scripts/smoke.ps1 target\release\ktb.exe
# No network, no model and no host. Needs git and its sh, which runs the checks.
param([Parameter(Mandatory)][string]$Ktb)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$ktb = (Resolve-Path $Ktb).Path
$work = Join-Path ([IO.Path]::GetTempPath()) ("ktb-smoke-" + [Guid]::NewGuid())
$start = Get-Location
$saved = @{}
foreach ($k in 'HOME', 'USERPROFILE', 'LOCALAPPDATA', 'KTESIO_HOME', 'KTESIO_NO_UPDATE_CHECK', 'GIT_CONFIG_NOSYSTEM', 'PATH') {
  $saved[$k] = [Environment]::GetEnvironmentVariable($k)
}

# Step LABEL EXIT TEXT ARGS [STDIN]: `ktb ARGS` exits EXIT and prints TEXT.
function Step($label, $want, $text, [string[]]$a, $in = '') {
  $script:out = ($in | & $ktb @a 2> (Join-Path $work 'err')) -join "`n"
  $got = $LASTEXITCODE
  $why = if ($got -ne $want) { "exit $got, wanted $want" } elseif (-not $script:out.Contains($text)) { "no '$text' in the reply" }
  if ($why) { throw "FAIL ${label}: $why`n$script:out`n$(Get-Content -Raw (Join-Path $work 'err'))" }
  Write-Host "ok   $label"
}
# Field NAME: the first "NAME":"value" of the last reply.
function Field($name) { [regex]::Match($script:out, "`"$name`":`"([^`"]*)`"").Groups[1].Value }
function Repo-Git { git @args; if ($LASTEXITCODE -ne 0) { throw "git $args failed" } }
function Put($file, $text) { [IO.File]::WriteAllText((Join-Path $work "repo/$file"), $text) }

try {
  New-Item -ItemType Directory -Force (Join-Path $work 'home'), (Join-Path $work 'repo/src'), (Join-Path $work 'bin') | Out-Null
  # doctor wants the ktb it runs as to be the one on PATH.
  $ktb = (Copy-Item $ktb (Join-Path $work 'bin') -PassThru).FullName
  $h = Join-Path $work 'home'
  $env:HOME = $h; $env:USERPROFILE = $h; $env:LOCALAPPDATA = $h
  $env:KTESIO_HOME = Join-Path $h 'ktesio'
  $env:KTESIO_NO_UPDATE_CHECK = '1'; $env:GIT_CONFIG_NOSYSTEM = '1'
  $env:PATH = (Join-Path $work 'bin') + [IO.Path]::PathSeparator + $env:PATH
  Set-Location (Join-Path $work 'repo')

  Repo-Git init -q
  Repo-Git config user.email smoke@example.com
  Repo-Git config user.name smoke
  Put ktesio.toml "[index]`nmodel = `"off`"`n`n[verify]`ndetect = false`ncommands = [`"git grep -q minus -- src/lib.rs`"]`n"
  $lib = "pub fn add(a: i32, b: i32) -> i32 {`n    a + b`n}`n"
  Put src/lib.rs $lib

  Step '--version' 0 'ktb ' @('--version')
  Write-Host $out
  Step 'init' 0 '"state":"created"' @('init', '--host', 'claude', '--json')
  Repo-Git add -A
  Repo-Git commit -qm start
  Step 'sync' 0 '"files":1,' @('sync', '--json')
  Step 'record' 0 '"id":"dec-' @('record', 'decision', '--title', 'Sums never overflow', '--path', 'src/lib.rs', '--json') 'The caller checks the range first.'
  $dec = Field id
  Step 'recall' 0 $dec @('recall', '--text', 'overflow', '--json')
  Step 'recall by id' 0 'The caller checks' @('recall', $dec, '--full', '--json')
  Step 'plan' 0 '"slice":"slc-' @('plan', '--json') '{"tasks": [{"goal": "Add minus to src/lib.rs", "files": ["src/lib.rs"]}]}'
  $task = Field id
  Step 'pack' 0 'pub fn add' @('pack', $task, '--json')
  Repo-Git add -A
  Repo-Git commit -qm plan --allow-empty
  Put src/lib.rs ($lib + "// not yet`n")
  Step 'a failing check' 1 '"pass":false' @('verify', $task, '--commit', '--json')
  Put src/lib.rs ($lib + "pub fn minus(a: i32, b: i32) -> i32 {`n    a - b`n}`n")
  Step 'verify --commit' 0 '"pass":true' @('verify', $task, '--commit', '--json')
  if (-not ((git log -1 --format=%B) -match "^Ktesio-Task: $task")) { throw 'FAIL the commit names no task' }
  Step 'status' 0 '"next":{' @('status', '--json')
  Step 'check' 0 '"ok":true' @('check', '--all', '--json')
  Step 'digest' 0 $task @('digest', '--json')
  Step 'doctor' 0 '"ok":true' @('doctor', '--json')
  Step 'mcp' 0 '"id":2,"result"' @('mcp') @(
    '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"smoke","version":"1"}}}'
    '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"status","arguments":{}}}'
  )

  # A check over its limit is ended, and verify answers.
  Put ktesio.toml "[index]`nmodel = `"off`"`n`n[verify]`ndetect = false`ncommands = [`"sleep 60`"]`ntimeout_s = 2`n"
  $t = [Diagnostics.Stopwatch]::StartNew()
  Step 'a timeout ends the check' 1 '"pass":false' @('verify', 'Wait', '--json')
  if ($t.Elapsed.TotalSeconds -gt 40) { throw "FAIL the timeout took $($t.Elapsed.TotalSeconds) s" }
  Write-Host 'smoke test passed'
} finally {
  Set-Location $start
  foreach ($k in $saved.Keys) { [Environment]::SetEnvironmentVariable($k, $saved[$k]) }
  Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}
# The last ktb above exits 1 on purpose, and CI reports that $LASTEXITCODE.
exit 0
