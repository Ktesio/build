+++
id = "int-tgaz61"
kind = "intent"
title = "Signed Sigstore TUF root refresh, optional installer provenance, and full Windows CI parity"
created = "2026-12-23"
paths = ["crates/ktesio-cli/src/provenance.rs", "crates/ktesio-cli/src/update.rs", "docs/static/install.sh", "docs/static/install.ps1", ".github/workflows/ci.yml"]
+++

Complete Ktesio Build's supply-chain and cross-platform guarantees: automatic verified TUF root rotation for `ktb update`, optional provenance verification in the install scripts, and full core crate test parity on Windows CI. For users on every OS relying on long-lived binary installs.

Out of scope: requiring gh on curl | sh machines without --require-provenance, or breaking offline tests.

ac1: `ktb update --refresh-roots` (and automatic refresh when embedded roots expire or fail rotation) verifies signed TUF root/targets metadata chains before updating cached Sigstore trusted roots, failing closed on rollback, expiry, or bad threshold signatures.
ac2: `docs/static/install.sh` and `docs/static/install.ps1` verify release provenance via `gh attestation verify` when `gh` is present (and support `--require-provenance` / `KTB_REQUIRE_PROVENANCE=1` to fail closed without `gh`), tested offline in scripts/test-install.sh and scripts/test-install.ps1.
ac3: `.github/workflows/ci.yml`'s windows job compiles and runs core unit tests across the workspace crates cleanly on Windows without regressions.
