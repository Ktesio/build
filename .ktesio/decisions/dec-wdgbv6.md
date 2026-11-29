+++
id = "dec-wdgbv6"
kind = "decision"
title = "Skill and tier agent files use the ktb- prefix; init cleans up kb-* leftovers"
created = "2026-11-29"
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-hosts/packages", "crates/ktesio-cli/src/doctor.rs"]
tags = ["naming"]
+++

Skill folders and tier agent files are ktb-build, ktb-shape, ktb-fast and the rest, and Codex profiles are ktb-<tier>.config.toml (`codex exec --profile ktb-fast`). The old `kb-` prefix was a third spelling next to Ktesio Build and `ktb`, so users had two short prefixes to learn. What dec-ceqf26 kept stays as it is.

Migration: `ktb init` removes what it wrote under the old names, for every host whether picked or not: `.agents/skills/kb-*` and `.claude/skills/kb-*` (links or copies), `.claude/agents/kb-*.md`, `.github/agents/kb-*.agent.md`, `.zcode/agents/kb-*.md`, and `~/.codex/kb-<tier>.config.toml` (user-level, so only with --yes or a yes at the prompt). Only the known names are touched, and only when the content shows init wrote them: a front matter `name:` line with the old name, or the `# Ktesio Build` header of a Codex profile. A skill folder loses only SKILL.md and stays if it holds anything else. `ktb doctor` lists what is left as an `old names` row. No alias skills ship: they would double the always-loaded skill descriptions for a pre-release rename.
