# Ktesio Build

Memory, context, routing and verification for AI coding hosts. Ktesio is not an agent loop: Claude Code, Codex and others run the conversation, and Ktesio supplies a living model of the project, small context packs, the cheapest model tier that can do each task, and verification instead of document gates.

Status: **M0, the skeleton.** One binary, `ktesio`, with `init`, `doctor`, `mcp`, `status`, `recall` and `record`, the MCP tools `status`, `recall` and `record`, and the `kb-help` skill. Private until the first release.

## Install and set up a repo

```sh
cargo install --path crates/ktesio-cli   # puts `ktesio` on PATH; hosts start it as `ktesio mcp`
cd your-repo
ktesio init          # detects Claude Code and Codex, writes config, skills, agents, MCP entries
ktesio doctor        # what each host can do here, and the fallback when it can't
```

`init` is idempotent: a rerun writes only files whose content changed, and keeps your edits to `ktesio.toml`. User-level files (Codex tier profiles in `~/.codex/`) are written only after one yes, or with `--yes`.

| Host | Skills | Tier routing | MCP entry |
| --- | --- | --- | --- |
| Claude Code | `.claude/skills/<name>` symlinked to `.agents/skills/<name>` | `.claude/agents/kb-{fast,balanced,deep,triage}.md` with `model` and `effort` | `.mcp.json` |
| Codex | `.agents/skills/<name>` | `~/.codex/kb-{fast,balanced,deep}.config.toml`, used as `codex exec --profile kb-fast` | `.codex/config.toml` (loaded for trusted projects) |

## Commands

```
ktesio init [--host auto|claude|codex[,..]] [--yes] [--dry-run]
ktesio doctor [--json]
ktesio status [--json]
ktesio recall [ID..] [--kind K] [--full] [--limit N] [--json]
ktesio record KIND --title T [--link REL:ID].. [--supersedes ID].. [--confidence 0-1 --leash N] < body
ktesio mcp
```

Each MCP tool has a command of the same name and the same JSON. Output is JSON when stdout is not a terminal (or with `--json`) and one short screen when it is. Exit codes: 0 ok, 1 a check failed, 2 usage error, 3 environment problem.

## The `.ktesio/` format

One record per file, Markdown with TOML front matter, reviewed in PRs like code:

```
.ktesio/decisions/dec-06c2yb.md
+++
id = "dec-06c2yb"
kind = "decision"
title = "Hand-rolled synchronous MCP server, not rmcp"
created = "2026-11-26"
links = ["depends_on:int-4k2m9p"]   # rel: implements | depends_on | touches | verified_by
supersedes = ["asm-7q1x0d"]         # replaced records; they are never edited
+++

Body in Markdown.
```

Kinds and id prefixes: intent `int`, decision `dec`, contract `con`, assumption `asm` (needs `confidence` and `leash`), question `qst`, lesson `les`, control `ctl`. Ids are random, so records made on different branches never collide. `.ktesio/cache/` is git-ignored and rebuildable.

`ktesio.toml` maps the fast, balanced and deep tiers to each host's model and effort, and holds the token budgets. Codex tiers default to `model = "default"` (Codex's own model, tiered by effort), so no machine-specific model name is committed.

Inside a host, `init` never prompts: user-level files are skipped unless you pass `--yes`.

## Budgets (checked in CI)

| Budget | Limit | Where |
| --- | --- | --- |
| Cold start | < 20 ms median (`ktesio status`) | `scripts/cold-start.py` |
| Each skill or agent file | < 1,200 tokens (estimated) | `crates/ktesio-cli/tests/budgets.rs` |
| All 9 tool schemas | < 1,500 tokens (estimated) | same |
| One tool reply | < 2,000 tokens unless asked for more | `ktesio.toml` `budgets.reply` |

## Layout

```
crates/ktesio-model   record types, .ktesio/ format, ktesio.toml, the M0 operations
crates/ktesio-hosts   host and model detection, installers, capability tables
crates/ktesio-mcp     MCP server over stdio
crates/ktesio-cli     the ktesio binary
packages/             skills and agent definitions, one source for every host
```

## License

Apache-2.0. See [LICENSE](LICENSE).
