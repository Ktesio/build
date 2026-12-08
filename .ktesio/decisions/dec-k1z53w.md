+++
id = "dec-k1z53w"
kind = "decision"
title = "Default run host stays the first headless host alphabetically"
created = "2026-12-08"
links = ["touches:int-rxnxk1"]
paths = ["crates/ktesio-cli/src/runner.rs", "docs/content/docs/run.md"]
tags = ["run", "unattended"]
subject = "keep-alphabetical-default-host-rule-opencode"
+++

With no `[run] host` and no host session, `ktb run` picks the first host, alphabetically, among the tiers set that has a headless adapter. OpenCode now has one, so a repo with both opencode and zcode tiers defaults to opencode. Keep the rule as it is (no special case) and say it in run.md; set `[run] host` to choose another. Taken unattended under the release goal.
