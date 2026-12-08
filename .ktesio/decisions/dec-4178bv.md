+++
id = "dec-4178bv"
kind = "decision"
title = "A repo is OpenCode's only with an OpenCode config or agents folder, not a bare .opencode"
created = "2026-12-07"
links = ["implements:int-qgbqyf"]
paths = ["crates/ktesio-hosts/src/detect.rs"]
tags = ["hosts", "init"]
subject = "opencode-repo-marker"
+++

A repo is OpenCode's only when it holds `opencode.json`, `opencode.jsonc`, `.opencode/opencode.json`, `.opencode/opencode.jsonc` or `.opencode/agents`. A bare `.opencode` folder does not count: BMAD installs write `.opencode/commands` into repos that do not use OpenCode.

This narrows int-qgbqyf#ac6, which listed a bare `.opencode`.
