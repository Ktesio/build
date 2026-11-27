# Ktesio Build

Memory, context, routing and verification for AI coding hosts. Ktesio is not an agent loop: Claude Code, Codex and others run the conversation, and Ktesio supplies a living model of the project, small context packs, the cheapest model tier that can do each task, and verification instead of document gates.

Status: **M4 and M5: Copilot and ZCode hosts, comparison harness, learning router, team sharing, cost per change.** One binary, `ktesio`; nine MCP tools (`status`, `recall`, `record`, `sync`, `pack`, `plan`, `verify`, `check`, `digest`), each with a command of the same name; the skills `kb-help`, `kb-sync`, `kb-shape`, `kb-build`, `kb-check`, `kb-digest`, `kb-migrate` and `kb-learn`. A context pack builds in ~15 ms on a 100k-line repo (budget: 1 s, checked in CI). Private until the first release.

## Install and set up a repo

```sh
cargo install --path crates/ktesio-cli   # puts `ktesio` on PATH; hosts start it as `ktesio mcp`
cd your-repo
ktesio init          # detects Claude Code, Codex, Copilot CLI and ZCode, writes config, skills, agents, MCP entries
ktesio doctor        # what each host can do here, and the fallback when it can't
```

`init` is idempotent: a rerun writes only files whose content changed, and keeps your edits to `ktesio.toml`. User-level files (Codex tier profiles in `~/.codex/`) are written only after one yes, or with `--yes`.

| Host | Skills | Tier routing | MCP entry |
| --- | --- | --- | --- |
| Claude Code | `.claude/skills/<name>` symlinked to `.agents/skills/<name>` | `.claude/agents/kb-{fast,balanced,deep,triage,review}.md` with `model` and `effort` | `.mcp.json` |
| Codex | `.agents/skills/<name>` | `~/.codex/kb-{fast,balanced,deep}.config.toml`, used as `codex exec --profile kb-fast` | `.codex/config.toml` (loaded for trusted projects) |
| GitHub Copilot CLI | `.agents/skills/<name>` | `.github/agents/kb-*.agent.md`; headless `copilot -p --model M --effort E` | `.mcp.json` |
| ZCode | `.agents/skills/<name>` | `.zcode/agents/kb-*.md` with `model` and `effort` | `.agents/mcp.json` |

T3 Code drives Claude Code or Codex underneath, so a repo set up for those works in T3 Code as is.

## Commands

```
ktesio init [--host auto|claude|codex|copilot|zcode[,..]] [--yes] [--dry-run]
ktesio doctor [--json]
ktesio status [--json]
ktesio recall [ID..] [--kind K] [--text Q] [--from ID [--edge REL] [--depth N]] [--full] [--limit N]
ktesio record KIND --title T [--link REL:ID].. [--supersedes ID].. [--path P].. [--tag T].. [--subject S] [--ref R]
              [--confidence 0-1 --leash N] [--check CMD --severity error|warn] < body
ktesio sync [--full]
ktesio pack [TASK|ID] [--file F].. [--id ID].. [--tier fast|balanced|deep]
ktesio plan [--file F] < plan.json
ktesio verify TASK [--commit] [--tokens N]
ktesio run [SLICE|TASK] [--host claude|codex|copilot|zcode] [--dry-run]
ktesio check [--all]
ktesio digest [--since D] [--peek]
ktesio accept ASM [--note T]
ktesio reject ASM [--note T] [--revert]
ktesio import [--from bmad|speckit] [--dry-run] [--cleanup]
ktesio report
ktesio share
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

## Plan, guard and verify

`plan` (MCP `plan`) takes a slice the host model describes, tasks with files, a check and acceptance ids, plus the calls it would make without asking, and decides everything else in Rust:

- **Tier per task** from cheap signals: files and lines touched, modules that depend on them, contracts in scope, a test-coverage heuristic, the task kind and risk tags (`money`, `auth`, `migration`, `public-api`, ... raise the floor to balanced). Outcomes teach it: a task kind that passes first try at a cheaper tier 4 times in 5 (3+ samples) moves there, and about one task in ten probes a tier down. Only scores near a tier boundary or vague tasks go to the `kb-triage` agent, and its verdict is cached per kind.
- **How it runs** on this host: a Claude Code subagent with the tier's model and effort, `codex exec --profile kb-<tier>` when those profiles exist, or inline.
- **Parallel groups**: the walking skeleton alone first, then tasks that share no files and no dependencies together.
- **Cost of being wrong** for each call: reversibility (schema, money, auth, public API, dependencies), direction (scope, user-facing behaviour) and fan-out. Cheap and confident: assume. Uncertain but cheap: probe the code first. Costly and uncertain, user-facing copy, or a tag in `[guard] always_ask`: ask. At most 3 asks reach the person, as one card with lettered options; the rest wait as questions. A call an active decision already answers is `settled` and cites it, so a second feature reuses the first one's choices without being told.
- **Assumptions with a leash**: each assumed call is recorded with how many tasks may build on it (`[guard] leash`, 2 for costly calls, 50 for cheap ones). When the leash is spent, `verify` pauses only that branch until the assumption is settled.

`verify` runs the task's own check, then the repo's tests, type checks and lint (from `[verify] commands`, or detected: Cargo, npm/pnpm/yarn/bun scripts, pytest, ruff, Go, Gradle, Maven), per-path rules (`[[verify.rules]]` levels and coverage floors), and `control` records in scope. With `require_ac_tests` (default on) each acceptance check must be cited by a test as `<intent-id>#ac1`. Passing commands are cached by the tree's content hash, so an unchanged tree is not tested twice. On a pass with `--commit` it makes one commit per task with `Ktesio-Task`, `Ktesio-Slice`, `Ktesio-Intent` and `Ktesio-Assumption` trailers (plus the tracker reference from the intent's `ref`), and it stores the outcome. On a fail it says `retry`, then `escalate` one tier, then `stop`.

`run` drives a planned slice headless, with no model choice by hand. For each task in group order it builds the prompt from the task and its context pack (computed in Rust, zero tokens), runs it on the tier `plan` chose through the host's CLI (`claude -p --model M --effort E --output-format stream-json`, `codex exec --json -c model_reasoning_effort=E` or `--profile kb-<tier>` when those profiles exist, `copilot -p --model M --effort E`, `zcode -p --json`, or any command in `[run] cmd`), reads the real token use and cost back, and calls `verify`. A failure retries once at the same tier with the failure in the prompt, then escalates one tier, then stops that branch only: its work is stashed and its dependents are skipped. An attempt that changes no file for `[run] stall_s` seconds (600) is stopped as stuck and escalates straight away, and its tokens are still counted. A task waiting on an assumption whose leash is spent is paused before anything runs.

`check` finds drift: invalid files, broken links, two active decisions on one `subject`, `paths` that match no file, records whose code changed after they were written, spent leashes. `digest` is the one screen: commits built since the last digest, assumptions to settle, drift, open questions, tokens by tier with the planning and rolled-back shares (estimates unless the host reports tokens). `accept` turns an assumption into a decision; `reject` writes a "Rejected:" decision with the reason, lists the commits built on it (`git log --grep "Ktesio-Assumption: <id>"`), and with `--revert` reverts their code in one commit while keeping every record.

`import` turns BMAD (v4 `docs/`, v6 `_bmad-output/`) and SpecKit (`.specify/`, `specs/*/`) documents into records: specs, PRDs, epics and stories become intents with `acN:` checks; architecture, ADRs, plans, research and the constitution become decisions; answered clarifications become decisions and `[NEEDS CLARIFICATION]` markers questions; API contracts become contracts. Each record keeps its `source`, so a re-import skips what it has and supersedes what changed. `--cleanup` removes only the framework's scaffolding.

## Learning, teams and cost per change

Every verified attempt is stored as an outcome. The router reads the last 20 outcomes per task kind and tier, so it follows model changes instead of averaging over all time: a kind that passes first try at a cheaper tier moves down, and one that keeps failing moves up, with one probe a tier lower about every tenth task.

Teams share what each clone learned through git, with no server. `ktesio share` (or every task commit, with `[team] share = true` in `ktesio.toml`) writes `.ktesio/learned/<member>.toml`: counts per task kind and tier, with no task text and no names. The member id is random. `plan` reads every other member's file, so a teammate's runs teach your router too.

`ktesio report` shows cost per merged change, release over release. A change is a planned task whose commit is on HEAD, and its cost counts every attempt, failed ones included. Releases are git tags; commits after the last tag are "unreleased". Work that never reached HEAD is listed separately. This counts the task runs; the planning session around them is reported by the host.

## Benchmark

`scripts/bench-e2e.py KTESIO --host claude|codex` runs three fixtures from `bench/`, each a fresh git repo: a greenfield CLI, a feature in an existing repo (money-tagged, reusing a recorded decision), and a refactor. Each gets `ktesio init`, a plan of tasks and calls (no tiers), `ktesio run`, then hidden acceptance tests. It reports pass, the tiers each task used, attempts, tokens, cost and time. `--host solution` replays reference solutions instead of a model; CI runs it, plus forced-retry and forced-escalation variants, at zero tokens.

`scripts/bench-compare.py` compares Ktesio with SpecKit, BMAD and plain Claude Code on the same fixtures, scored by hidden tests; results, one page per date and version, are in [docs/benchmarks/](docs/benchmarks/README.md).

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
crates/ktesio-guard   plan: routing, cost of being wrong, ask / probe / assume
crates/ktesio-verify  verify, check, digest, accept / reject and rollback lists
crates/ktesio-mcp     MCP server over stdio
crates/ktesio-cli     the ktesio binary
packages/             skills and agent definitions, one source for every host
```

## License

Apache-2.0. See [LICENSE](LICENSE).
