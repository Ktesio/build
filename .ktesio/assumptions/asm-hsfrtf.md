+++
id = "asm-hsfrtf"
kind = "assumption"
title = "refuse and name ktb update"
created = "2026-11-29"
links = ["depends_on:int-q33ghc"]
paths = ["crates/ktesio-cli/src/init.rs", "crates/ktesio-cli/src/update.rs", "crates/ktesio-cli/tests/cli.rs", "crates/ktesio-hosts/src/install.rs", "crates/ktesio-hosts/src/lib.rs", "crates/ktesio-model/src/lib.rs", "crates/ktesio-model/src/version.rs"]
tags = ["init", "mcp", "migrate", "naming", "release"]
confidence = 0.75
leash = 2
+++

A stamp from a newer ktb stops init and asks for ktb update

Assumed: refuse and name ktb update
