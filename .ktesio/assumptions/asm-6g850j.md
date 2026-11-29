+++
id = "asm-6g850j"
kind = "assumption"
title = "model off"
created = "2026-11-29"
paths = ["crates/ktesio-cli/tests/goal.rs"]
tags = ["test"]
confidence = 0.85
leash = 50
+++

Goal test repos set [index] model = "off" in their ktesio.toml (as cli.rs does for one test) instead of dropping curl from PATH or sharing one pre-fetched model through KTESIO_HOME

Assumed: model off
