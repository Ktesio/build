+++
id = "dec-wdgbv6"
kind = "decision"
title = "Skills and agents are named ktb-*, after the command; init removes the old kb-* installs"
created = "2026-11-29"
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-hosts/packages", "crates/ktesio-cli/src/doctor.rs"]
tags = ["naming"]
+++

Skills and agents take the command's prefix: ktb-build, ktb-shape, ktb-fast and the rest, and Codex profiles are ktb-<tier>.config.toml (`codex exec --profile ktb-fast`). `kb-` matched neither the product (Ktesio Build) nor the command (`ktb`, dec-ceqf26), so users had two short names to learn. Everything dec-ceqf26 kept as `ktesio` stays.

Migration: `ktb init` removes what it wrote under the old names, for every host whether picked or not: `.agents/skills/kb-*` and `.claude/skills/kb-*` (links or copies), `.claude/agents/kb-*.md`, `.github/agents/kb-*.agent.md`, `.zcode/agents/kb-*.md`, and `~/.codex/kb-<tier>.config.toml` (user-level, so only with --yes or a yes at the prompt). Only the known names are touched, and only when the content shows init wrote them: a front matter `name:` line with the old name, or the `# Ktesio Build` header of a Codex profile. A skill folder loses only SKILL.md and stays if it holds anything else. `ktb doctor` lists what is left as an `old names` row. No alias skills ship: they would double the always-loaded skill descriptions for a pre-release rename.
