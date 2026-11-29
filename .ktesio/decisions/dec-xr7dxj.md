+++
id = "dec-xr7dxj"
kind = "decision"
title = "doctor lists what init would change; status points at the dry run"
created = "2026-11-29"
links = ["implements:int-btbjgc"]
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-cli/src/init.rs", "crates/ktesio-cli/src/doctor.rs"]
tags = ["init"]
subject = "stale-note"
+++

A repo whose installed skills and agents are behind was told to run `ktb init` (the `skills` note of `status`, doctor's `installed files` row, one stderr line; dec-k2y4mv), but not what that would touch. The ask was for `status` to list it.

Chosen: doctor lists it, and `status` points at the dry run.

- doctor's `installed files` row ends with the files init would create, update or remove: the first four and a count of the rest. It is the plan init makes, applied dry, for the hosts `ktb init` picks with no `--host` (the choice moved into ktesio-hosts as `auto_hosts`, so both use it), so what is named is what init then changes. Folders and user-level files are left out. A dry run now compares a copied skill folder (where links can't be made) with what the run is about to write to its source, so doctor and `ktb init --dry-run` both count it.
- The `skills` note and the stderr line now end "Run `ktb init` (`ktb init --dry-run` lists what it changes)." They still cost one stat and one 64-byte read.

Why not in `status`: it is the first call of every session, in any repo, cloned ones included. Listing means reading AGENTS.md, CLAUDE.md, the MCP configs and every installed file on each call while the stamp is stale, with no size or file-type check (a repo can ship a link to a pipe there), and detecting hosts, which can start `ps` under nested hosts. The stamp check was built to avoid exactly that. doctor already reads all of it and is run by choice.

With a stamp from a newer ktb nothing is listed: this ktb can't know what that one writes.
