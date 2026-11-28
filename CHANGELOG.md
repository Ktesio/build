# Changelog

All notable changes to Ktesio Build. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow [Semantic Versioning](https://semver.org/). Each version's section becomes the notes of its GitHub release.

## [0.0.2] - 2026-11-28

### Added

- `ktb update` installs the latest version the way `ktb` was installed: Homebrew, cargo or the release binary, checked against `SHA256SUMS`. `--dry-run` says what it would run. At a terminal, `ktb` says once a day when a new version is out; agent runs, CI and `ktb mcp` never check, and `KTESIO_NO_UPDATE_CHECK=1` turns it off. (#21)
- One-line install scripts: `curl -fsSL https://build.ktesio.dev/install.sh | sh` on macOS and Linux, `irm https://build.ktesio.dev/install.ps1 | iex` on Windows. (#20)
- [install.md](https://build.ktesio.dev/install.md), a guide a coding agent follows to install `ktb`, run `ktb init` and check it with `ktb doctor`. (#22)
- `status` always returns `next`: one action, its command and why. `ktb status --left` (MCP: `status {left: true}`) lists what's left. Both come from committed records and git, so every clone gets the same answer. (#24)
- `ktb run --intent GOAL --max-usd N` (or `--max-tokens N`) works through a goal's unfinished intents unattended, one fresh host session each, and stops at a hard spend cap. New `[run]` keys: `max_usd`, `max_tokens`, `goal_tier` and `session_s`. A custom runner reports usage with a `ktesio-usage: TOKENS [USD]` line. (#25)
- `scripts/bench-recall.py` measures retrieval quality of `recall` and `pack`, with floors checked in CI. (#23)
- The docs site, [build.ktesio.dev](https://build.ktesio.dev). (#18)

### Fixed

- `ktb import` reads BMAD from the folders its config names and keeps acceptance checks, build status, ADRs, change proposals and deferred work. SpecKit import reads the current template and the status in `tasks.md`. In a repo with both, `ktb import` without `--from` exits 2 and names each. (#26)
- The MCP `record` tool schema lists `ref`, `source`, `check` and `severity`, so a host can write a control through MCP. (#19)

### Changed

- The records page documents every front matter rule and link type, and a test keeps it in step with the code. (#19)

## [0.0.1] - 2026-11-27

First release on crates.io: `cargo install ktesio-build` installs `ktb`, a CLI and an MCP server with the same commands, for Claude Code, Codex, GitHub Copilot CLI and ZCode. It covers project memory in `.ktesio/`, context packs, routing across fast, balanced and deep tiers, verification with commit trailers, and `ktb import` from BMAD and SpecKit.

[0.0.2]: https://github.com/Ktesio/build/releases/tag/v0.0.2
[0.0.1]: https://crates.io/crates/ktesio-build/0.0.1
