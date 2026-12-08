+++
id = "int-6hpybg"
kind = "intent"
title = "A plain ktb init keeps a set-up repo's hosts and names new ones"
created = "2026-12-08"
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-cli/src/init.rs"]
tags = ["init"]
+++

A plain `ktb init` (`--host auto`) took the hosts in `ktesio.toml` plus every host detected on the machine, so refreshing a set-up repo after an upgrade added any host whose CLI or config folder is there: 0.0.25 added OpenCode to repos that never chose it, with its tiers and `.opencode/` files, and `ktb run` could then switch host (#225). For anyone upgrading ktb in a repo already set up.

Out of scope: removing a host from a repo, `ktb run`'s host order, and what `--host` with a list does.

ac1: in a repo with `[tiers.*]` in `ktesio.toml`, `ktb init` with no `--host` covers only those hosts and writes no tiers or files for a host detected since.
ac2: that run names each host it found and left out, in `not_added` with `--json` and in a hint giving the `ktb init --host ...` command that adds it; `--host` with that list adds it.
ac3: in a repo with no hosts yet, `ktb init` with no `--host` still covers every host it detects.
