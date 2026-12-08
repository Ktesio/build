+++
id = "dec-kjed14"
kind = "decision"
title = "A plain init keeps a set-up repo's hosts; a host detected later is named, not added"
created = "2026-12-08"
links = ["implements:int-6hpybg", "depends_on:dec-f2e1kb"]
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-cli/src/init.rs"]
tags = ["init", "public-api"]
subject = "init-auto-hosts"
+++

`ktb init` with no `--host` (`--host auto`, and doctor's list of what init would change, through `auto_hosts`) covers the hosts in `ktesio.toml`'s `[tiers.<host>]` tables when there are any, and every detected host only in a repo with none. A host detected in a set-up repo is reported, not installed: `not_added` in JSON, and a hint with the `ktb init --host <configured>,<found>` command. `--host` with a list is unchanged, and `ktb update`'s refresh already named the configured hosts. Not chosen: adding a detected host that has repo files (BMAD writes OpenCode and Claude folders into repos that do not use them, and a teammate's files are no choice of this repo); asking at a terminal (`--yes` and agents never see the question, and an upgrade should not need an answer). Why: a refresh after updating to 0.0.25 added OpenCode, with its tiers and `.opencode/` files, to every repo on a machine with the `opencode` CLI, and with no `[run] host` could move `ktb run` to it (#225).
