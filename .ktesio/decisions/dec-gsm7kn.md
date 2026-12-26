+++
id = "dec-gsm7kn"
kind = "decision"
title = "Pure-Rust Sigstore TUF root refresh, optional installer provenance, and Windows CI parity"
created = "2026-12-26"
links = ["implements:int-tgaz61"]
paths = ["crates/ktesio-cli/src/tuf.rs", "crates/ktesio-cli/src/provenance.rs", "crates/ktesio-cli/src/update.rs", "docs/static/install.sh", "docs/static/install.ps1", ".github/workflows/ci.yml"]
tags = ["security", "ci"]
subject = "tuf-install-windows"
+++

`ktb update --refresh-roots` (and automatic refresh when cached or embedded Sigstore roots expire or fail root trust checks) runs a zero-dependency pure-Rust TUF §5.3–5.7 client in `crates/ktesio-cli/src/tuf.rs` bootstrapped from the embedded Sigstore Public Good TUF root (`sigstore_tuf_root.json`). It implements OLPC canonical JSON (escaping only `\` and `"`), threshold signature verification over P-256, P-384, and Ed25519 with deduplicated key IDs, multi-hop `N+1.root.json` rotation verified against both old and new root thresholds, rollback protection against cached metadata versions, expiry checks, exact length and SHA-256 checks on `trusted_root.json`, and `provenance::parse_trusted_roots` validation before atomically writing `<cache>/tuf/`. Any failure leaves cached roots untouched.

Both `docs/static/install.sh` and `docs/static/install.ps1` run `gh attestation verify` against `Ktesio/build`, `.github/workflows/release.yml`, and `refs/heads/main` (falling back to `refs/tags/v<version>` for hand-pushed tags) whenever `gh` is on `PATH`, failing closed on bad provenance. Without `gh`, they verify `SHA256SUMS` unless `--require-provenance` / `KTB_REQUIRE_PROVENANCE=1` is set, in which case they fail closed before unpacking.

`.github/workflows/ci.yml`'s `windows` job runs `cargo test --locked --workspace --lib --bins` across all workspace crates in addition to `cargo build --locked` and `scripts/smoke.ps1`.
