+++
id = "dec-f1hgn1"
kind = "decision"
title = "model off"
created = "2026-12-09"
supersedes = ["asm-6g850j"]
paths = ["crates/ktesio-cli/tests/goal.rs"]
tags = ["test"]
+++

goal.rs test repos write [index] model = "off"

Goal test repos set [index] model = "off" in their ktesio.toml (as cli.rs does for one test) instead of dropping curl from PATH or sharing one pre-fetched model through KTESIO_HOME

Assumed: model off
