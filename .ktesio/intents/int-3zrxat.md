+++
id = "int-3zrxat"
kind = "intent"
title = "init --host leaves other hosts on their kb- names"
created = "2026-11-29"
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-cli/tests/cli.rs"]
tags = ["init"]
+++

ac1: a `ktb init --host` run that leaves out a host in `ktesio.toml` removes only Claude Code's own `kb-*` links and agents, and only when Claude Code is in the run. Every other old-name file stays and shows as `skipped` with the reason.
ac2: a run that covers every host in `ktesio.toml` removes them all.
ac3: `~/.codex/kb-<tier>.config.toml` go only when Codex is in the run.
