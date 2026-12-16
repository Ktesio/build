# AGENTS.md

Instructions for coding agents working on this repo. People: see [CONTRIBUTING.md](CONTRIBUTING.md).

Ktesio Build is a Rust workspace that ships one binary, `ktb`: a CLI and an MCP server with the same commands. [README](README.md) says what it does; [Development](docs/content/docs/development.md) has the crate layout.

## Commands

Run these before you commit. CI runs the same:

```sh
cargo fmt --all
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

When you touch indexing, packs, startup or the run loop, also run the budget checks:

```sh
cargo build --release --locked
python3 scripts/cold-start.py target/release/ktb      # < 20 ms; status on 400 records < 30 ms CPU (80 on macOS); binary < 28 MB on Linux
python3 scripts/bench-pack.py target/release/ktb      # < 1 s on 100k lines
python3 scripts/bench-scale.py target/release/ktb     # growth from 400 to 2,000 records and 500 to 5,000 files (measured only); first sync < 40 MB on Linux
python3 scripts/bench-recall.py target/release/ktb    # recall hit@1 >= 62%, hit@5 >= 84%; pack hit@5 >= 80%, on the pinned records
python3 scripts/bench-e2e.py target/release/ktb --host solution
```

When you change how records, plans or the index are written, and before a release, run the kill test as well (not in CI; about 15 s, up to a minute on a loaded machine):

```sh
python3 scripts/chaos.py target/release/ktb           # kill -9 during sync, record and plan, 120 times; nothing may break
```

When you change embeddings, ranking or the model, compare with `--model <spec>` and update `scripts/bench-recall.json` when a target moves. The floors apply to the commit it pins (`corpus`), so a new record cannot fail them; HEAD's figures are only reported.

## Rules

- **Speed and size are features.** Don't add a dependency, a thread pool, an async runtime or a network call without a measured reason. Skill and agent files stay under 1,200 tokens and all tool schemas under 1,500; `crates/ktesio-cli/tests/budgets.rs` enforces it.
- **Read the decisions first.** `.ktesio/decisions/` records why the code is the way it is. Read the ones for the area you change. Records are never edited once used: write a new one with `--supersedes`. Record any new design choice in the same PR.
- **Skills and agents live in `crates/ktesio-hosts/packages/`.** `.agents/`, `.claude/` and `.codex/` are installed copies. Edit `crates/ktesio-hosts/packages/`, then refresh with `cargo run -q -p ktesio-build -- init --host claude,codex`.
- **Names.** The product is Ktesio Build in prose. `ktb` is the command. Commit trailers `Ktesio-Task:`, `Ktesio-Intent:` and `Ktesio-Assumption:` are parsed by `digest`: don't rename them.
- **Docs** are for developers and agents: short, exact, no internal plan names. Update README and `docs/content/docs/` when a command, flag, reply or file format changes. `docs/` is the Zola site for build.ktesio.dev: pages are Markdown with YAML front matter, internal links use `@/docs/<page>.md`, and `cd docs && zola build` fails on a broken one; `sh docs/check.sh` holds the site's own rules. Numbers the site shows live in `docs/data/facts.toml`: when a budget, floor or benchmark figure moves, change it there too.
- **Never commit** `bench-real/`, private repo code or anything with secrets.

## Commits and pull requests

- PR titles use Conventional Commits (`feat:`, `fix(index):`, `docs:`, ...). CI checks them, and PRs are squash-merged, so the title becomes the commit.
- Fill in the PR template, including **AI assistance** (CI checks it). Add a trailer to commits you wrote, for example `Assisted-by: Claude Code (claude-opus-5-5)`. `Co-Authored-By:` is accepted too.
- One change per PR, with tests. The person who opens it must have read and run it.

<!-- ktesio-build:begin (managed by `ktb init`) -->
## Ktesio Build

This repo runs on Ktesio Build. Use its skills and tools for all work here:

- Code changes (features, fixes, refactors): the `ktb-build` skill. Edit outside it only when the user asks for a one-off edit.
- Context: start from the ktesio `status` (its `next` says what to do) and `pack` tools, not broad repo reads (no MCP: `ktb <tool> --json`).
- Decisions: `recall` before deciding again, `record` what you decide.
- `ktb-shape` for a new product, big feature or broad goal (a release), `ktb-sync` after a pull or branch switch, `ktb-help` when unsure.
- Don't run other workflow frameworks (BMAD, SpecKit) here; `ktb-migrate` imports them.
<!-- ktesio-build:end -->
