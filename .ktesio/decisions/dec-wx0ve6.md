+++
id = "dec-wx0ve6"
kind = "decision"
title = "Resolve relative CODEX_HOME from the directory that invoked ktb"
created = "2026-12-19"
links = ["implements:int-4kh72e", "depends_on:dec-3pvwpw", "depends_on:dec-yt06yv"]
paths = ["crates/ktesio-hosts/src/exec.rs"]
+++

A caller in a subdirectory can select a different profile from the one Codex sees after it starts at the repo root. Resolve the Codex home against the caller's working directory before launch. Give an explicit CODEX_HOME in the child environment precedence. Use that same absolute path for profile matching, the child and rollout usage. Keep profile matching disabled for repos without Codex tiers even when a home is set. Other hosts retain their own folder rules.
