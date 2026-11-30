+++
id = "int-tyw031"
kind = "intent"
title = "A deleted .codex/config.toml stays deleted"
created = "2026-11-30"
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-cli/src/init.rs", "crates/ktesio-cli/src/update.rs", "crates/ktesio-cli/src/doctor.rs"]
tags = ["init"]
+++

ac1: with `.codex/config.toml` missing and a commit that deleted it, `ktb init` with no `--host` and the refresh `ktb update` starts leave it missing; its step is `skipped`, with a note naming the commit, `ktb init --host codex` and why `codex exec` needs the entry.
ac2: `ktb init --host codex` writes it back.
ac3: doctor's Codex `mcp client` row names the deleting commit and the same fix.
ac4: a repo whose history never had the file gets it from `ktb init` as before.
ac5: the `git log` lookup happens only when the file is missing and init would write it.
