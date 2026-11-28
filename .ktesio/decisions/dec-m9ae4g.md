+++
id = "dec-m9ae4g"
kind = "decision"
title = "Headless sessions get a deny list for machine-wide installs"
created = "2026-11-28"
paths = ["crates/ktesio-hosts/src/exec.rs"]
tags = ["run"]
subject = "headless-deny"
+++

Claude runs with `--disallowedTools Bash(<cmd>:*)` and Copilot with `--deny-tool shell(<cmd>)` for each entry of `DENY`: sudo, system package managers, global npm/pip/cargo/go/gem installs, rustup and mise/asdf global changes. Codex keeps its workspace-write sandbox. Why: a goal session ran `brew install` and changed 49 formulae; a prompt rule alone did not stop it.
