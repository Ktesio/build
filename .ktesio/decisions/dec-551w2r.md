+++
id = "dec-551w2r"
kind = "decision"
title = "Releases also publish to crates.io (trusted publishing) and the Homebrew tap (deploy key)"
created = "2026-11-27"
links = ["depends_on:dec-r7m2kq"]
paths = [".github/workflows/release.yml", "Cargo.toml", "crates/ktesio-cli/Cargo.toml", "crates/ktesio-hosts/src/install.rs"]
tags = ["release"]
subject = "release"
+++

A release tag also publishes every workspace crate to crates.io and, for a non-pre-release, pushes Formula/ktb.rb to Ktesio/homebrew-tap. Both run after the GitHub release, so an irreversible crates.io upload never happens for a tag whose binaries failed.

- crates.io: `ktb` depends on all nine library crates, so all ten publish, in dependency order, with `cargo publish`. Internal workspace dependencies carry the workspace version (a test keeps them equal). The binary's package is `ktesio-build`, so `cargo install ktesio-build` reads like the product; its directory stays `crates/ktesio-cli` so record paths stay valid. The skill and agent sources moved from `packages/` into `crates/ktesio-hosts/packages/`, because `include_str!` of a file outside the crate breaks the published crate.
- Auth is crates.io trusted publishing (OIDC, short-lived token): no stored token to leak or expire. It needs each crate to exist, so the first version is published by hand. Already-published crates are skipped, so a re-run finishes a partial publish.
- Pre-releases publish crates (cargo install ignores them by default) but not the formula, so `brew upgrade` only sees releases.
- Homebrew: the formula is written in the workflow from the checksums (no script, no formula template file), covering macOS and Linux on arm64 and x86_64. It is pushed with an SSH deploy key scoped to the tap: it can't touch other repos and doesn't expire, unlike the PAT Hekma's tap job uses, which lapsed once. Pushing skips while this repo is private, since brew fetches archives anonymously.
- No GoReleaser, cargo-dist or cargo-release: each would add a tool to trust and keep in step for what is about 60 lines of YAML.
