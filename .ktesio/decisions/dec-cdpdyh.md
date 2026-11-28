+++
id = "dec-cdpdyh"
kind = "decision"
title = "Self-update: interactive-only daily check from the crates.io index; update by install method"
created = "2026-11-28"
links = ["depends_on:dec-551w2r"]
paths = ["crates/ktesio-cli/src/update.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["release"]
subject = "self-update"
+++

`ktb update` installs the latest version the way `ktb` was installed, found from the canonical path of the running binary: a Homebrew `Cellar` runs `brew upgrade ktb`, `$CARGO_HOME/bin` runs `cargo install --locked ktesio-build@X`, a cargo `target/` folder only prints the rebuild command, and anything else (the install script's `~/.local/bin`, a manual download) is a release binary replaced in place. No install receipt file: path detection costs no read at startup, and the one-line install script (a separate change) installs the binary to `~/.local/bin`, which this treats as a release binary.

- Latest version: the crates.io sparse index (`index.crates.io/kt/es/ktesio-build`), a static CDN file with no rate limit or API token, which works while the repo is private. Every channel publishes after the GitHub release (dec-551w2r), so a version in the index has its binaries. Yanked versions are skipped; pre-releases count only for someone on one.
- Binary replace: download the archive and `SHA256SUMS` from the release with the system `curl` (as the model fetch does), check SHA-256 (implemented in-crate, about 60 lines, test vectors in tests), unpack with `tar`, run the new `ktb --version`, then one `rename` over the old file (Windows renames the running exe aside to `.ktb-old.exe` first). curl is limited to https (file for tests); the version string from the index must be strict `X.Y.Z[-pre]`, since it reaches URLs, paths, the cargo argument and the terminal. SHA256SUMS comes from the same release, so it guards against corruption, not a compromised release; signing is future work. After brew or cargo, the installed version is checked, because `brew upgrade` succeeds quietly while the tap lags the release. No HTTP or hash crate: binary size and supply chain stay as they are.
- Automatic check: only when stdout and stderr are terminals, no host marker is set (CLAUDECODE, CODEX_*), `CI` is unset and `KTESIO_NO_UPDATE_CHECK` is not set; never for `ktb mcp`. Agents therefore pay one isatty call. A stale (24 h) cache is refreshed by a detached `ktb __update-check` child; the parent stamps the cache first so concurrent runs start one check, and starts none when the cache can't be written. The notice is one stderr line, at most once a day. `ktb update` never prompts: typing it is the consent, and scripts can run it.
- Cache: `$KTESIO_HOME/update` or `<user cache>/ktesio/update`, three text lines (checked, latest, noted).
