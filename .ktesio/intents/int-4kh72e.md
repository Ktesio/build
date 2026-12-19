+++
id = "int-4kh72e"
kind = "intent"
title = "Run Codex with the effective tier, model and effort in each repository"
created = "2026-12-19"
paths = ["crates/ktesio-cli/src/runner.rs", "crates/ktesio-hosts/src/exec.rs"]
+++

A balanced profile alone could cause runs to name missing fast and deep profiles. Use a matching profile only for its configured tier and effective values. Respect CODEX_HOME and manual profiles.

ac1: With only balanced installed, fast and deep runs use explicit effective flags. Matching profiles still work, and absent or mismatched settings use explicit arguments without probing the host.
ac2: A stub proves dry-run and execution agree for default and custom models and for two repositories sharing a home. Preserve dec-bbw5qb.
