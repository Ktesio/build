+++
id = "dec-3pvwpw"
kind = "decision"
title = "Select a Codex profile per attempt by tier, model and effort"
created = "2026-12-19"
links = ["implements:int-4kh72e", "depends_on:dec-bbw5qb", "depends_on:dec-h1f0kh", "depends_on:dec-yt06yv"]
paths = ["crates/ktesio-cli/src/runner.rs", "crates/ktesio-hosts/src/exec.rs"]
+++

Several repos can share a Codex home and configure different tiers. When building the command for a dry run or a real attempt, read only the requested tier's ktb-<tier>.config.toml in the home resolved by host_home. Use --profile when the top-level model and model_reasoning_effort match the repo's tier. A host-default model requires an omitted model key. Other manual settings can stay.

If the file is absent, unreadable, malformed or mismatched, pass the tier's flags directly, omitting -m for the host default. This keeps dry runs local and leaves user files untouched.
