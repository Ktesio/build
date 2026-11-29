# Changelog

All notable changes to Ktesio Build. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow [Semantic Versioning](https://semver.org/). Each version's section becomes the notes of its GitHub release.

## [0.0.5] - 2026-11-29

After updating, run `ktb update` once more inside each repo, or `ktb init` there: either one refreshes the repo's skills and agents and writes its `.ktesio/installed` stamp. Commit the stamp with them.

### Added

- `ktb update` also refreshes the repo it runs in. After it installs a new version, it runs the new binary's `init` for the hosts in `ktesio.toml` and reports what changed as `repo` in its reply. It does the same when `ktb` is already the latest and the repo is behind. User-level files still need `ktb init --yes`, and under `sudo` it leaves the repo alone. (#42)
- A repo whose skills and agents are behind says so. `ktb init` records what it installed in `.ktesio/installed` (the version and a hash of the packaged skills, agents and rules). When that doesn't match the running `ktb`, `status` carries a `skills` note with the command to run, `ktb doctor` shows an `installed files` row, and at a terminal other commands print one line on stderr. Piped output and `ktb mcp` are unchanged. (#42)
- `[verify] env` sets variables for every verify command, `detach = false` runs them in `ktb`'s process group with the terminal as stdin, and `detect = false` runs no detected commands. (#38)
- Plan tasks take an `id`, and `depends` and `triage[].task` take a position or an id. `amend: true` with `slice` changes only the tasks given. (#38)
- A plan task takes `match`, literal text the files to change contain, so a sweep over folders is sized by the files that hold it. (#40)
- `plan` reads each check when the plan is written. It refuses one that doesn't parse or that runs a script from outside the repo, and warns in a new `warn` field about an empty option value, an unset variable or a command that isn't on `PATH`. (#41)
- `ktb import` keeps every check of a long PRD, splitting it into part intents past 6 KB, and reads `### FR-n` headings and `AC<n>` numbers. A dry run lists, as `references`, the tracked files that still mention each path cleanup removes. (#39)
- `ktb check` warns about an active record whose status says it was dropped. (#39)

### Changed

- `ktb init` with no `--host` covers the hosts already in `ktesio.toml` as well as the ones it detects. It stops when the repo's skills were written by a newer `ktb`, so teammates on different versions don't overwrite each other's files, and it never writes through a symlink that leads out of the repo. (#42)
- `verify --commit` stages tracked changes plus the untracked files that are the task's: created since the slice was planned, or named in its `files`. The rest stay out and are named in `flags`. Free-text verify with untracked files in the tree stops and lists them; `git add` what belongs, then pass `--tracked`. (#38)
- A re-plan keeps each task's id, and a done task stays done. (#38)
- A failed check's output keeps its failure lines wherever they are, and what is cut is saved to `.ktesio/cache/logs/<task>.log`. (#38)
- A task is sized by the files it touches: a folder or glob without `match` goes to triage instead of counting every file in it, dependents are distinct modules outside the touched files, and a `docs` task scores no blast radius. (#40)
- An imported document whose status says superseded, cancelled or rejected arrives as history, so recall, packs and `status` leave it out. (#39)
- `ktb import --cleanup` removes the BMAD or SpecKit rules block from `AGENTS.md` and `CLAUDE.md` and rewrites the Ktesio Build block, and a session that started under the old block is told in its next tool reply. (#39)

### Fixed

- A required question (the copy rule, or a `[guard] always_ask` tag) is always on the plan's question card, and the card names the questions it left out. A reason is no longer printed twice. (#40)
- The "user-facing files changed" flag reads the change: an edit that only touches comments, trailing spaces or blank lines no longer raises the `ux` and `copy` lenses. (#41)
- Changes only under `.ktesio/` run none of the repo's commands, and `verify --commit` on a done task commits them without counting an attempt. (#38)
- A verify command that leaves a child holding its output open no longer holds verify up. (#38)
- `ktb verify` fails a task that removed the Ktesio Build block from `AGENTS.md`. (#39)
- Text recall no longer answers with a superseded record. (#39)

## [0.0.4] - 2026-11-29

### Changed

- Skills and agents are named after the command: `ktb-build`, `ktb-shape`, `ktb-sync`, `ktb-check`, `ktb-digest`, `ktb-help`, `ktb-learn`, `ktb-migrate`, and the tier agents `ktb-fast`, `ktb-balanced`, `ktb-deep`, `ktb-triage` and `ktb-review`. Codex profiles are `~/.codex/ktb-<tier>.config.toml` (`codex exec --profile ktb-fast`). Run `ktb init` in each repo after updating: it removes the `kb-*` skills, links, agents and Codex profiles it wrote before (Codex profiles with `--yes`), keeping any files you added, and `ktb doctor` lists what is left as `old names`. (#36)

## [0.0.3] - 2026-11-29

### Added

- When a goal run (`ktb run --intent`) reaches its cap mid-session, it asks whether to `keep` the session going, `pause` it to inspect the tree (then `continue`, `redo` or `kill`), or `kill` it, stashing its uncommitted work. Answer with `ktb run --answer WORD [RUN]` or in the run's terminal; `ktb status` puts the question first in `next`. No answer within `[run] cap_wait_s` (default 1800) pauses it. (#33)
- `ktb run --intent G --reset-spend` stops counting earlier runs of the goal against its cap. (#31)
- A goal run's reply lists the stashes that stopped tasks left. (#32)
- `ktb <command> --help` prints that command's help instead of the global help. (#32)

### Fixed

- Unattended sessions can't change the machine: Claude and Copilot sessions are denied `sudo`, system package managers, global installs and global toolchain changes, and every host is told to stop and name a missing tool. (#29)
- `ktb init` in a clone nested inside another repo writes to the clone: the repo root is the first folder holding `.git`. (#29)
- A goal's shaping session only shapes, and `ktb plan` refuses tasks for a goal with unfinished parts and names the next part, so commits name the part. (#29)
- A goal run passes over a blocked part and still builds the parts that don't depend on it, then lists each blocked part with its session's last line. The cap counts every run of the goal, so a rerun can't start it over. (#31)
- Verify stops paying for attempts that can't pass: a check that fails because a tool isn't installed, or because it needs a clean tree, answers `stop` with the reason instead of retrying and escalating. (#30, #31)
- Acceptance ids are stored bare whatever form `plan` gets, and ids the intent doesn't list are refused, so verify no longer asks for `int-x#int-x#ac1`. (#30)
- pytest is detected only when the repo configures it or a test imports it, not from a `tests/` folder next to `pyproject.toml`. (#30)
- `docs` and `chore` tasks no longer need an acceptance test; their commit's `Ktesio-Checks:` trailer counts as cited. (#30)
- Markers and skipped tests are counted in code only, not in docs, changelogs or READMEs, and `Iterator::skip` no longer counts as a skipped test. (#32)
- A failed check that printed nothing, or a host run with no reply, is stored with a reason. (#32)
- Commit subjects are cut at a word, and a subject that repeats a recent one names the task's first file. (#32)
- `ktb check` no longer reports decisions that extend each other through `depends_on` as contradictions. (#32)

### Changed

- `ktb status` greps only the files changed since the last status, using a per-file cache in `.ktesio/cache/scan`, so it stays fast on large trees. (#32, #34)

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

[0.0.5]: https://github.com/Ktesio/build/releases/tag/v0.0.5
[0.0.4]: https://github.com/Ktesio/build/releases/tag/v0.0.4
[0.0.3]: https://github.com/Ktesio/build/releases/tag/v0.0.3
[0.0.2]: https://github.com/Ktesio/build/releases/tag/v0.0.2
[0.0.1]: https://crates.io/crates/ktesio-build/0.0.1
