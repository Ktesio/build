+++
id = "dec-e4t0yc"
kind = "decision"
title = "ktb- names; init removes kb-* files in a run for every host"
created = "2026-11-29"
links = ["implements:int-3zrxat"]
supersedes = ["dec-wdgbv6"]
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-hosts/packages", "crates/ktesio-cli/src/doctor.rs"]
tags = ["naming", "init"]
subject = "old-names"
+++

Skill folders and tier agent files are ktb-build, ktb-shape, ktb-fast and the rest; Codex profiles are ktb-<tier>.config.toml. What dec-ceqf26 kept stays. As in dec-wdgbv6, init removes only known `kb-*` names whose content shows it wrote them, a skill folder loses only SKILL.md, and no alias skills ship.

Changed: `ktb init --host claude` removed every host's `kb-*` names and wrote `ktb-*` only for Claude, so Copilot and ZCode had no tier agents. Now old names go in a run that covers every host in ktesio.toml. A run for some hosts removes only Claude Code's own links and agents, since the shared `.agents/skills/kb-*` name the other hosts' `kb-*` agents and profiles. `~/.codex/kb-<tier>.config.toml` serve every repo, so they need Codex in the run. What stays is a `skipped` step with the reason.

Not chosen: widening a `--host` run to every configured host.
