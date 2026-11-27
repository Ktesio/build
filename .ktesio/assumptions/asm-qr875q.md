+++
id = "asm-qr875q"
kind = "assumption"
title = "rename package only"
created = "2026-11-27"
paths = ["AGENTS.md", "Cargo.lock", "Cargo.toml", "crates/ktesio-cli/Cargo.toml", "crates/ktesio-cli/tests/release.rs", "crates/ktesio-hosts/packages", "crates/ktesio-hosts/src/install.rs"]
tags = ["naming", "release"]
confidence = 0.85
leash = 2
+++

Keep the crate directory crates/ktesio-cli and rename only the package to ktesio-build, so record paths stay valid

Assumed: rename package only
