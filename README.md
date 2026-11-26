# Ktesio Build

Memory, context, routing and verification for AI coding hosts. Ktesio is not an agent loop: Claude Code, Codex and others run the conversation, and Ktesio supplies a living model of the project, small context packs, the cheapest model tier that can do each task, and verification instead of document gates.

Status: **M1, index and recall.** One binary, `ktesio`, with `init`, `doctor`, `mcp`, `status`, `recall`, `record`, `sync` and `pack`; the MCP tools `status`, `recall`, `record`, `sync` and `pack`; the `kb-help` and `kb-sync` skills. A context pack builds in ~15 ms on a 100k-line repo (budget: 1 s, checked in CI). Private until the first release.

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
ktesio record KIND --title T [--link REL:ID].. [--supersedes ID].. [--path P].. [--tag T].. [--subject S] [--confidence 0-1 --leash N] < body
ktesio sync [--full]
ktesio pack [TASK|ID] [--file F].. [--id ID].. [--tier fast|balanced|deep]
ktesio recall --text "query"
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

## The index and context packs

`ktesio sync` keeps a rebuildable cache in `.ktesio/cache/index.db` (SQLite): every file's symbols with signatures and doc lines (tree-sitter; Rust, TypeScript/TSX, JavaScript, Python, Go, Java, C#, Kotlin, Vue and Svelte script blocks, CSS/SCSS design tokens), module edges, a copy of the records, FTS5 full-text search and quantized vectors. Unchanged files cost a `stat`; vectors are keyed by the hash of their text, so nothing is embedded twice. Vendored, generated and git-ignored files are skipped.

Embeddings run locally inside the binary: static [model2vec](https://github.com/MinishLab/model2vec) embeddings (default `minishlab/potion-base-8M`), fetched once per machine with `curl` into the user cache folder and converted to a compact file. No ONNX runtime, no network at query time. Set `[index] model = "off"` or a local folder in `ktesio.toml`; without a model, search falls back to full-text plus graph walks and `ktesio doctor` says so.

`ktesio pack` (MCP `pack`) gives an agent the slice of the project its task needs: the intent, records whose `paths` cover the touched code, linked records, signatures of the files in scope, the modules that use them or that they use, and hybrid search hits, cut to the tier's token budget (4k / 12k / 30k by default). Repo-wide controls, lessons and decisions come first so the host's prompt cache reuses that prefix. Each pack lists the records it included. Packs are cached until the index changes.

## Budgets (checked in CI)

| Budget | Limit | Where |
| --- | --- | --- |
| Cold start | < 20 ms median (`ktesio status`) | `scripts/cold-start.py` |
| Each skill or agent file | < 1,200 tokens (estimated) | `crates/ktesio-cli/tests/budgets.rs` |
| All 9 tool schemas | < 1,500 tokens (estimated) | same |
| One tool reply | < 2,000 tokens unless asked for more | `ktesio.toml` `budgets.reply` |
| Context pack on a 100k-line repo | < 1 s wall, end to end | `scripts/bench-pack.py` |

## Layout

```
crates/ktesio-model   record types, .ktesio/ format, ktesio.toml, the M0 operations
crates/ktesio-hosts   host and model detection, installers, capability tables
crates/ktesio-store   the SQLite cache: files, symbols, edges, records, FTS5, vectors
crates/ktesio-index   tree-sitter extraction and incremental sync
crates/ktesio-embed   local static embeddings, model fetch and conversion
crates/ktesio-context context packs and hybrid search
crates/ktesio-mcp     MCP server over stdio
crates/ktesio-cli     the ktesio binary
packages/             skills and agent definitions, one source for every host
```

## License

Apache-2.0. See [LICENSE](LICENSE).
