+++
id = "dec-cr807j"
kind = "decision"
title = "cargo-deny checks advisories, yanked crates, sources and licences on every pull request and daily"
created = "2026-12-16"
links = ["implements:int-asf52b"]
paths = ["deny.toml", ".github/workflows/deny.yml", "Cargo.lock"]
tags = ["ci", "dependencies"]
subject = "dependency-gate"
+++

The `deny` workflow runs cargo-deny on `Cargo.lock` on every pull request and once a day on main: RustSec advisories, yanked crates, any source but crates.io, and licences outside the list in `deny.toml`. The tool version and the actions are pinned. An advisory that does not reach ktb is ignored in `deny.toml` with its reason.

Why: Dependabot reads GitHub's advisory database, which lacks some RustSec advisories, and it does not report yanks. v0.0.35 shipped with three on serde_json 1.0.154 (RUSTSEC-2026-0649, -0650, -0659) and a yanked serde 1.0.229, and nothing said so. None of the three is known to reach ktb. They are gone with serde_json 1.0.157 and serde 1.0.230.

It runs on every pull request, not only those that touch `Cargo.lock`, because it is a required check, and one that does not start leaves a pull request waiting. The price is that a new advisory blocks every open pull request until main takes the fixed version or an `ignore` line; that is one small pull request. The daily run finds it on a quiet day; GitHub mails its failure to whoever last changed the schedule.

Licences are in because the binary links every crate and the list is five entries; a crate under another licence needs a line there.

Not chosen: cargo-audit, which checks neither sources nor licences; opening an issue on failure, which needs a token that can write.
