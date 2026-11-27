# Development

## Layout

```
crates/ktesio-model   record types, the .ktesio/ format, ktesio.toml, status / recall / record
crates/ktesio-hosts   host and model detection, installers, capability tables, headless runners
crates/ktesio-store   the SQLite cache: files, symbols, edges, records, FTS5, vectors, outcomes
crates/ktesio-index   tree-sitter extraction and incremental sync
crates/ktesio-embed   local static embeddings, model fetch and conversion
crates/ktesio-context context packs and hybrid search
crates/ktesio-guard   plan: routing, cost of being wrong, ask / probe / assume, team learning
crates/ktesio-verify  verify, check, digest, accept / reject, rollback lists, command detection
crates/ktesio-mcp     MCP server over stdio
crates/ktesio-cli     the ktesio binary: commands, run, import, report
packages/             skills and agent definitions, one source for every host
bench/                end-to-end fixtures with hidden acceptance tests
scripts/              benchmarks and budget checks
```

Ktesio records its own design decisions in `.ktesio/decisions/`. Read the relevant ones before you change a part of the code.

## Checks

```sh
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Budgets checked in CI

| Budget | Limit | Where |
| --- | --- | --- |
| Cold start | < 20 ms median (`ktesio status`) | `scripts/cold-start.py` |
| Each skill or agent file | < 1,200 tokens (estimated) | `crates/ktesio-cli/tests/budgets.rs` |
| All 9 tool schemas | < 1,500 tokens (estimated) | same |
| One tool reply | < 2,000 tokens unless asked for more | `ktesio.toml` `budgets.reply` |
| Context pack on a 100k-line repo | < 1 s wall, end to end | `scripts/bench-pack.py` |

## End-to-end fixtures

`scripts/bench-e2e.py KTESIO --host claude|codex` runs the three fixtures in `bench/`, each in a fresh git repo:

- a greenfield CLI;
- a feature in an existing repo, tagged `money`, that reuses a recorded decision;
- a refactor.

Each fixture gets `ktesio init`, a plan of tasks and calls with no tiers, `ktesio run`, and then the hidden acceptance tests. The script reports pass or fail, the tiers each task used, attempts, tokens, cost and time.

`--host solution` replays reference solutions instead of a model. CI runs it at zero tokens, along with forced-retry and forced-escalation variants.

`scripts/bench-compare.py` compares Ktesio with SpecKit, BMAD and plain Claude Code. See [Benchmarks](benchmarks/README.md).
