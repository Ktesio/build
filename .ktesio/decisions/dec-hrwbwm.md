+++
id = "dec-hrwbwm"
kind = "decision"
title = "OpenCode init edits an existing .opencode/opencode.jsonc in place, else writes .opencode/opencode.json"
created = "2026-12-07"
links = ["implements:int-qgbqyf"]
paths = ["crates/ktesio-hosts/src/install.rs"]
tags = ["hosts", "public-api"]
subject = "read-existing-opencode-opencode-jsonc-stripping"
+++

When a repo already has `.opencode/opencode.jsonc`, `ktb init --host opencode` updates it in place, keeping its comments, to add or refresh `mcp.servers.ktesio`; if that can't be done without rewriting the user's file, init reports it and leaves the file alone. With no `.jsonc`, init writes `.opencode/opencode.json`, merging into an existing one and keeping its other keys.

Why: Islam's answer to the plan card for slc-447k5s (2026-12-07): option a, the recommended one. A second config file next to the user's `.jsonc` would split their OpenCode config in two.

Not chosen: always writing `.opencode/opencode.json` alongside a `.jsonc`.
