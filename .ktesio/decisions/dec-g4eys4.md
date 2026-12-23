+++
id = "dec-g4eys4"
kind = "decision"
title = "Verify release provenance in-process with pure-Rust Sigstore v0.3 verification"
created = "2026-12-23"
links = ["implements:int-9fskdp", "touches:int-6215cs", "depends_on:dec-9e3jq8", "depends_on:dec-nbrdkw", "depends_on:dec-m3bbm1"]
paths = ["crates/ktesio-cli/src/provenance.rs", "crates/ktesio-cli/src/sigstore_trusted_root.json", "crates/ktesio-cli/src/update.rs", ".github/workflows/release.yml", "deny.toml"]
tags = ["release", "update", "security"]
+++

`ktb update` verifies GitHub build provenance attestations (`application/vnd.dev.sigstore.bundle.v0.3+json`) in-process before extracting or executing a downloaded release binary, using pure-Rust crypto crates (`p256`, `p384`, `ed25519-compact`, `x509-cert`; adding `BSD-3-Clause` to `deny.toml` for `subtle`) and an embedded curated Sigstore Public Good trusted root (`crates/ktesio-cli/src/sigstore_trusted_root.json`, 5,747 bytes, Fulcio root and intermediate valid through 2031, Rekor v1 P-256 and Rekor v2 Ed25519 keys included). No external `gh` CLI or GitHub login is required (`dec-nbrdkw`). Measured release binary size on macOS is 24.51 MB (well under the 28 MB Linux budget) and cold start is 7.20 ms median (under 20 ms).

- Bundle delivery: `.github/workflows/release.yml` copies `steps.attest.outputs.bundle-path` to `dist/provenance.jsonl` right before `gh release create`, so `ktb update` downloads `provenance.jsonl` beside `SHA256SUMS` with zero GitHub API rate-limit pressure and full mirror support. For earlier releases (`v0.0.23..v0.0.39`) without the sidecar, `ktb update` falls back to GitHub's public unauthenticated Attestations API (`https://api.github.com/repos/Ktesio/build/attestations/sha256:<digest>`), keeping withdrawn-release rollbacks verified.
- Policy and fail-closed verification: Before `tar` or `ktb --version` runs, `ktb update` checks that `SHA256SUMS` has exactly one matching entry for the requested archive's SHA-256, verifies a Rekor inclusion proof (RFC 6962 Merkle proof, C2SP signed checkpoint, and SET when present), binds the Rekor entry to the DSSE payload and leaf certificate, verifies the X.509 Fulcio chain at Rekor's `integratedTime`, checks Fulcio OIDC extensions and SAN URI plus the SLSA v1 statement for `Ktesio/build`, `.github/workflows/release.yml`, and `refs/heads/main` or `refs/tags/v<version>`, and verifies both the archive and `SHA256SUMS` subjects. Any missing, malformed, untrusted or mismatched proof exits 3, installs nothing, never executes the downloaded binary, and leaves the installed binary and repository intact.
- Root rotation and recovery: Future root rotations update `crates/ktesio-cli/src/sigstore_trusted_root.json` via a reviewed PR; installs predating a rotation can pass an independently reviewed trusted root file via `KTESIO_PROVENANCE_ROOT`, verify manually with `gh attestation verify`, or switch to Homebrew, Cargo or mise.

Not chosen: shelling out to `gh attestation verify` (breaks binary installs without `gh`, contrary to `dec-nbrdkw`); `sigstore-verify` crate (pulls `aws-lc-rs` and `rustls-webpki`, requiring C/CMake/NASM and ISC/OpenSSL licenses outside `deny.toml`); skipping provenance on older releases (allows downgrade/substitution attacks).
