+++
id = "dec-rn4tt0"
kind = "decision"
title = "Install scripts on build.ktesio.dev pick the method, verify SHA256SUMS, install without sudo"
created = "2026-11-28"
links = ["depends_on:dec-r7m2kq"]
paths = ["docs/static/install.sh", "docs/static/install.ps1", "scripts/test-install.sh", "scripts/test-install.ps1", ".github/workflows/install.yml"]
tags = ["release"]
subject = "install"
+++

`curl -fsSL https://build.ktesio.dev/install.sh | sh` (macOS, Linux) and `irm https://build.ktesio.dev/install.ps1 | iex` (Windows) install ktb. The scripts are static files of the docs site, so they ship with no new service and deploy with the site.

install.sh picks, in order: the method that installed the ktb already on PATH (so a re-run upgrades instead of adding a second copy); Homebrew when brew exists and the tap has Formula/ktb.rb (one HEAD request); the prebuilt binary when one fits (Linux needs glibc 2.35+, read with getconf, so musl and older distros skip it; an x86_64 shell under Rosetta gets the arm64 build); else `cargo install --locked ktesio-build`. A missing or private release also falls back to cargo, which is the path today while Ktesio/build is private.

The latest tag comes from the redirect of github.com/Ktesio/build/releases/latest, not the REST API, so there is no rate limit and no JSON parsing. Archives are checked against the release's SHA256SUMS before anything is written; a mismatch installs nothing. Binaries go to ~/.local/bin (KTB_INSTALL_DIR) or %LOCALAPPDATA%\Programs\ktb, never with sudo, and replace the old file by rename so a running ktb is safe. An existing standalone ktb is replaced where it is when that directory is writable.

No install receipt file: `ktb update` detects the method from the resolved path of its own executable with the same rules (a /Cellar/ path is brew, $CARGO_HOME/bin is cargo, anything else a release binary), agreed with the self-update work. Both read the release asset names `ktb-<tag>-<target>.tar.gz` / `.zip` and `SHA256SUMS`, so release.yml must keep them.

POSIX sh, no bash, curl or wget; all code is in functions called from the last line, so a cut-off download runs nothing. Tests run against a fake release (file:// or localhost), no network, on Linux (dash, bash, shellcheck), macOS and Windows (PowerShell 7 and 5.1), only when the scripts change.
