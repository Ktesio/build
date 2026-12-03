+++
id = "int-khdqdp"
kind = "intent"
title = "Every release asset carries build provenance a user can verify"
created = "2026-12-03"
paths = [".github/workflows/release.yml", "crates/ktesio-cli/tests/release_attest.rs", "docs/content/docs/getting-started.md", "README.md"]
tags = ["release"]
ref = "Ktesio/build#198"
+++

Releases ship `SHA256SUMS` and per-asset digests. The archives already get a GitHub build provenance attestation, but `SHA256SUMS` does not, and nothing tells a user installing through mise, cargo or Homebrew how to check where the binaries were built (issue #198).
- ac1: the release workflow attests build provenance for every archive and for `SHA256SUMS`, with `actions/attest-build-provenance` pinned by commit SHA, in the job that publishes them, which alone holds `id-token: write` and `attestations: write`.
- ac2: what the release publishes, its order and its gates do not change; a test fails if a published file is left out of the attestation.
- ac3: the install docs (getting started and README) show `gh attestation verify <file> --repo Ktesio/build` and what mise, cargo and Homebrew users do.
