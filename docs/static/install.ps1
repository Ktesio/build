# Install ktb, the Ktesio Build command, on Windows:
#
#   irm https://build.ktesio.dev/install.ps1 | iex
#
# Installs the prebuilt x86_64 binary from GitHub Releases, checked against the
# release's SHA256SUMS, to %LOCALAPPDATA%\Programs\ktb and adds that folder to
# your user PATH. Arm64 Windows runs it under emulation. When no release can be
# downloaded, it falls back to `cargo install ktesio-build`.
#
# Environment: KTB_VERSION (vX.Y.Z, default the latest release), KTB_INSTALL_DIR,
# KTB_INSTALL_METHOD (binary or cargo), KTB_DOWNLOAD_URL (a mirror with
# <tag>\ktb-<tag>-<target>.zip and <tag>\SHA256SUMS).

& {
  $ErrorActionPreference = 'Stop'
  $ProgressPreference = 'SilentlyContinue'  # the progress bar makes downloads several times slower
  [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
  $repo = 'Ktesio/build'
  $target = 'x86_64-pc-windows-msvc'

  function Say($m) { [Console]::Error.WriteLine("ktb: $m") }

  function Install-Cargo($v) {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
      throw "no release to download, and cargo isn't installed. Install Rust from https://rustup.rs, then run this again."
    }
    Say 'building from crates.io with cargo; this takes a few minutes'
    $a = @('install', '--locked', 'ktesio-build')
    if ($v) { $a += @('--version', $v.TrimStart('v')) }
    & cargo @a
    if ($LASTEXITCODE -ne 0) { throw "cargo install failed" }
  }

  # The tag that /releases/latest redirects to. No API call, so no rate limit.
  function Get-Latest {
    $req = [Net.WebRequest]::Create("https://github.com/$repo/releases/latest")
    $req.Method = 'HEAD'
    $req.AllowAutoRedirect = $false
    try { $res = $req.GetResponse() } catch { return $null }
    $loc = $res.Headers['Location']
    $res.Close()
    if ($loc -match '/tag/(v[^/]+)$') { return $Matches[1] }
    return $null
  }

  $method = $env:KTB_INSTALL_METHOD
  $v = $env:KTB_VERSION
  if ($v -and -not $v.StartsWith('v')) { $v = "v$v" }
  # A ktb that cargo installed is updated with cargo, so you don't get a second copy.
  $have = Get-Command ktb -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
  $cargoBin = Join-Path $(if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }) 'bin'
  if (-not $method -and $have -and $have.Source.StartsWith($cargoBin, [StringComparison]::OrdinalIgnoreCase)) {
    Say "found $($have.Source), installed with cargo: updating it the same way"
    $method = 'cargo'
  }
  if ($method -eq 'cargo') { Install-Cargo $v; Say 'done. Next: cd your-repo; ktb init'; return }
  if ($method -and $method -ne 'binary') { throw "unknown method ${method}: use binary or cargo" }
  if (-not $env:PROCESSOR_ARCHITECTURE -or $env:PROCESSOR_ARCHITECTURE -notmatch '^(AMD64|ARM64)$') {
    if ($method) { throw "no prebuilt binary for $env:PROCESSOR_ARCHITECTURE" }
    Install-Cargo $v; return
  }

  if (-not $v) { $v = Get-Latest }
  if (-not $v) {
    if ($method) { throw "no release to download from github.com/$repo yet" }
    Say "no release to download from github.com/$repo yet; installing from crates.io instead"
    Install-Cargo $null; Say 'done. Next: cd your-repo; ktb init'; return
  }

  $name = "ktb-$v-$target"
  $base = if ($env:KTB_DOWNLOAD_URL) { $env:KTB_DOWNLOAD_URL } else { "https://github.com/$repo/releases/download" }
  $base = "$base/$v"
  $tmp = Join-Path ([IO.Path]::GetTempPath()) ("ktb-" + [Guid]::NewGuid())
  New-Item -ItemType Directory -Path $tmp | Out-Null
  try {
    Say "downloading $name"
    $zip = Join-Path $tmp 'a.zip'
    try { Invoke-WebRequest -UseBasicParsing -Uri "$base/$name.zip" -OutFile $zip }
    catch {
      if ($method) { throw "can't download $base/$name.zip" }
      Say "can't download $base/$name.zip; installing from crates.io instead"
      Install-Cargo $v; Say 'done. Next: cd your-repo; ktb init'; return
    }
    $sums = (Invoke-WebRequest -UseBasicParsing -Uri "$base/SHA256SUMS").Content
    if ($sums -is [byte[]]) { $sums = [Text.Encoding]::UTF8.GetString($sums) }
    $want = $null
    foreach ($line in $sums -split "`n") {
      $f = $line.Trim() -split '\s+'
      if ($f.Count -eq 2 -and $f[1].TrimStart('*') -eq "$name.zip") { $want = $f[0].ToLower() }
    }
    if (-not $want) { throw "SHA256SUMS has no line for $name.zip. Nothing installed." }
    $got = (Get-FileHash -Algorithm SHA256 -Path $zip).Hash.ToLower()
    if ($got -ne $want) { throw "checksum mismatch for $name.zip (expected $want, got $got). Nothing installed." }
    Expand-Archive -Path $zip -DestinationPath $tmp

    $dir = if ($env:KTB_INSTALL_DIR) { $env:KTB_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'Programs\ktb' }
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    $exe = Join-Path $dir 'ktb.exe'
    # A running exe can't be overwritten on Windows, but it can be renamed.
    if (Test-Path $exe) { Move-Item -Force $exe "$exe.old" }
    Copy-Item (Join-Path $tmp "$name\ktb.exe") $exe
    Remove-Item -Force "$exe.old" -ErrorAction SilentlyContinue
    Say "installed $(& $exe --version) at $exe"

    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (-not (($userPath -split ';') -contains $dir)) {
      [Environment]::SetEnvironmentVariable('Path', ($(if ($userPath) { "$userPath;" }) + $dir), 'User')
      $env:Path = "$env:Path;$dir"
      Say "added $dir to your user PATH; open a new terminal to use it"
    }
    Say 'done. Next: cd your-repo; ktb init'
  } finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
  }
}
