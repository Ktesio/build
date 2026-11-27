+++
id = "dec-vmssk2"
kind = "decision"
title = "rename package only"
created = "2026-11-27"
supersedes = ["asm-qr875q"]
paths = ["AGENTS.md", "Cargo.lock", "Cargo.toml", "crates/ktesio-cli/Cargo.toml", "crates/ktesio-cli/tests/release.rs", "crates/ktesio-hosts/packages", "crates/ktesio-hosts/src/install.rs"]
tags = ["naming", "release"]
+++

Islam chose 'Homebrew and crates.io', which renames the bin crate to ktesio-build

Keep the crate directory crates/ktesio-cli and rename only the package to ktesio-build, so record paths stay valid

Assumed: rename package only
