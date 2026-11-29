+++
id = "int-hryfpk"
kind = "intent"
title = "Host folders follow their variables"
created = "2026-11-29"
paths = ["crates/ktesio-hosts/src/detect.rs", "crates/ktesio-cli/src/runner.rs", "crates/ktesio-cli/src/doctor.rs"]
+++

A host's folder moves with its variable: `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `COPILOT_HOME`, `ZCODE_HOME`. Whatever reads that folder follows the variable, not `$HOME`.

- ac1: `ktb init` finds Copilot CLI and ZCode from `COPILOT_HOME` and `ZCODE_HOME` alone.
- ac2: with `CODEX_HOME` set, a Codex task gets `--profile ktb-<tier>` when init put the tiers there.
- ac3: `ktb doctor` reads Claude Code plugins from `$CLAUDE_CONFIG_DIR/settings.json`.
