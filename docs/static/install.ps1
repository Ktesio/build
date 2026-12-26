# Install ktb, the Ktesio Build command, on Windows:
#
#   irm https://build.ktesio.dev/install.ps1 | iex
#
# Leaves shims and mise pins to their version manager. Installs the prebuilt
# x86_64 binary from GitHub Releases, checked against the release's SHA256SUMS,
# to %LOCALAPPDATA%\Programs\ktb and adds that folder to
# your user PATH. Arm64 Windows runs it under emulation. When no release can be
# downloaded, it falls back to `cargo install ktesio-build`.
#
# Environment: KTB_VERSION (vX.Y.Z, default the latest release), KTB_INSTALL_DIR,
# KTB_INSTALL_METHOD (binary or cargo), KTB_REQUIRE_PROVENANCE (1 to fail closed
# when gh is absent), KTB_DOWNLOAD_URL (a mirror with <tag>\ktb-<tag>-<target>.zip
# and <tag>\SHA256SUMS).

& {
  $ErrorActionPreference = 'Stop'
  $ProgressPreference = 'SilentlyContinue'  # the progress bar makes downloads several times slower
  [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
  $repo = 'Ktesio/build'
  $target = 'x86_64-pc-windows-msvc'
  $requireProv = $false
  foreach ($arg in $args) {
    if ($arg -eq '-RequireProvenance' -or $arg -eq '--require-provenance') { $requireProv = $true }
  }
  if ($env:KTB_REQUIRE_PROVENANCE -match '^(?i:1|true|yes)$') {
    $requireProv = $true
  } elseif ($env:KTB_REQUIRE_PROVENANCE -and $env:KTB_REQUIRE_PROVENANCE -notmatch '^(?i:0|false|no)$') {
    throw "invalid KTB_REQUIRE_PROVENANCE=$($env:KTB_REQUIRE_PROVENANCE) (use 0 or 1)"
  }

  function Say($m) { [Console]::Error.WriteLine("ktb: $m") }

  function Check-Path($file) {
    if ($file -match "($miseRoot)\\(installs|shims)\\") {
      throw "$file is managed by mise. Set the version in mise.toml and run mise install."
    }
    if ($file -match '\\shims\\[^\\]+$') {
      throw "$file is a shim. Update ktb with your version manager."
    }
  }

  # Walk from the root so a junction into shims is checked before following
  # ktb.exe out of it. Restart at each link, including links in its target.
  function Resolve-InstallPath($file, [switch]$CheckBinary) {
    $full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($file)
    for ($hop = 0; $hop -le 32; $hop++) {
      if ($CheckBinary) { Check-Path $full }
      $parent = [IO.Path]::GetPathRoot($full)
      $linked = $false
      foreach ($part in $full.Substring($parent.Length).Split('\')) {
        $path = [IO.Path]::Combine($parent, $part)
        try { $item = Get-Item -LiteralPath $path -Force -ErrorAction Stop }
        catch [System.Management.Automation.ItemNotFoundException] {
          # A fresh install can have a missing directory or executable.
          return $full
        }
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
          $links = @($item.Target)
          if ($item.LinkType -notin 'Junction', 'SymbolicLink' -or $links.Count -ne 1 -or -not $links[0]) {
            throw "Cannot resolve link at $path. Nothing installed."
          }
          $targetPath = [IO.Path]::Combine($parent, $links[0])
          $full = [IO.Path]::GetFullPath($targetPath + $full.Substring($path.Length))
          $linked = $true
          break
        }
        $parent = $path
      }
      if (-not $linked) { return $full }
    }
    throw "Too many links resolving $file. Nothing installed."
  }

  $miseRoot = '\\mise'
  if ($env:MISE_DATA_DIR) {
    $data = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($env:MISE_DATA_DIR)
    $realData = Resolve-InstallPath $data
    $miseRoot += '|^' + [regex]::Escape($data.TrimEnd('\')) + '|^' + [regex]::Escape($realData.TrimEnd('\'))
  }
  function Check-Binary($file) {
    $null = Resolve-InstallPath $file -CheckBinary
  }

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
  if ($have) { Check-Binary $have.Source }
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

  $dir = if ($env:KTB_INSTALL_DIR) { $env:KTB_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'Programs\ktb' }
  $exe = Join-Path $dir 'ktb.exe'
  Check-Binary $exe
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
    $zip = Join-Path $tmp "$name.zip"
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
    $ghCmd = Get-Command gh -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $ghCmd) {
      if ($requireProv) {
        throw 'gh CLI is required when KTB_REQUIRE_PROVENANCE=1 / -RequireProvenance is set. Install https://cli.github.com and retry. Nothing installed.'
      }
      Say 'verified SHA256SUMS (install gh to also verify release provenance)'
    } else {
      $bundle = Join-Path $tmp 'provenance.jsonl'
      $hasBundle = $false
      try {
        Invoke-WebRequest -UseBasicParsing -Uri "$base/provenance.jsonl" -OutFile $bundle
        $hasBundle = $true
      } catch {
        $hasBundle = $false
      }
      $provOk = $false
      foreach ($ref in @('refs/heads/main', "refs/tags/$v")) {
        $ghArgs = @('attestation', 'verify', $zip, '--repo', $repo, '--signer-workflow', "$repo/.github/workflows/release.yml", '--source-ref', $ref)
        if ($hasBundle) { $ghArgs += @('--bundle', $bundle) }
        $prevEap = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        try {
          & $ghCmd @ghArgs *> $null
          if ($LASTEXITCODE -eq 0) { $provOk = $true }
        } finally {
          $ErrorActionPreference = $prevEap
        }
        if ($provOk) { break }
      }
      if (-not $provOk) {
        throw "release provenance verification failed for $name.zip. Nothing installed."
      }
      Say 'verified release provenance with gh'
    }
    Expand-Archive -Path $zip -DestinationPath $tmp

    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    # Stage beside the target so even a cross-volume copy finishes before
    # renaming a running exe. Restore it if the final rename fails.
    $stage = "$exe.$([Guid]::NewGuid())"
    $backup = "$stage.old"
    try {
      Copy-Item (Join-Path $tmp "$name\ktb.exe") $stage
      $replace = Test-Path -LiteralPath $exe
      if ($replace) { Move-Item -LiteralPath $exe -Destination $backup }
      try { Move-Item -LiteralPath $stage -Destination $exe }
      catch {
        if ($replace) {
          try { Move-Item -LiteralPath $backup -Destination $exe }
          catch { throw "Could not restore $exe. The original is at $backup. $_" }
        }
        throw
      }
      if ($replace) { Remove-Item -LiteralPath $backup -Force -ErrorAction SilentlyContinue }
    } finally {
      Remove-Item -LiteralPath $stage -Force -ErrorAction SilentlyContinue
    }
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
} @args
