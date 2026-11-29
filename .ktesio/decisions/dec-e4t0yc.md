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

Skill folders and tier agent files are ktb-build, ktb-shape, ktb-fast and the rest, and Codex profiles are ktb-<tier>.config.toml (`codex exec --profile ktb-fast`). The old `kb-` prefix was a third spelling next to Ktesio Build and `ktb`. What dec-ceqf26 kept stays as it is. Unchanged from dec-wdgbv6: only the known names are touched, and only when the content shows init wrote them (the `name:` line, the `# Ktesio Build` header of a Codex profile); a skill folder loses only SKILL.md and stays if it holds anything else; no alias skills ship.

Changed: `ktb init` no longer removes old-name files "for every host whether picked or not". `ktb init --host claude` in a repo that also ran Copilot and ZCode deleted their `kb-*` agents and wrote only Claude's `ktb-*` ones, so those hosts had no tier agents until someone ran init for them. Now:

- A run that covers every host in `ktesio.toml` (the condition for the `.ktesio/installed` stamp; `ktb init` with no `--host` is one) removes every old-name file in the repo.
- A run for only some of them removes Claude Code's own files (`.claude/skills/kb-*` links or copies, `.claude/agents/kb-*.md`) when Claude Code is in the run, and nothing else. Copilot, ZCode and Codex read the shared `.agents/skills/kb-*`, which name the `kb-*` agents and profiles, so those go together or not at all: a host is never left with an old skill whose agent is gone, and a Claude Code link never points at a removed folder.
- `~/.codex/kb-<tier>.config.toml` serve every repo on the machine, so they go only when Codex is in the run (and, as before, with --yes or a yes at the prompt).
- What stays is a `skipped` step with the reason, and doctor's `old names` row still lists it. Its fix is unchanged: `ktb init` covers every configured host and any it detects, and a host with old files is detected by them.

Not chosen: widening a `--host` run to every configured host when old names are found. It would write files, and ask for user-level Codex profiles, for hosts the person left out. Also not chosen: removing each host's files whenever that host is in the run. Copilot would then keep `kb-build` with no `kb-fast` to dispatch while another host waits.
