# Ktesio Build

Ktesio Build gives the coding agent you already use a memory, a budget and a definition of done. It isn't an agent itself: Claude Code, Codex, GitHub Copilot CLI or ZCode still runs the conversation. Ktesio Build adds four things:

- **Project memory.** Decisions, intents, contracts and assumptions are kept as small files in `.ktesio/`, reviewed in PRs like code, so the next feature reuses the last one's choices.
- **Context packs.** Each task gets only the code and records it needs, cut to a token budget. A pack built in 34 ms on a 100k-line repo in one measured run; CI fails a change that takes it past 1 s.
- **Routing.** Each task runs on the cheapest model tier (fast, balanced, deep) that reliably passes that kind of task, learned from your own outcomes.
- **Verification instead of document gates.** A task is done when its check, the repo's tests and your rules pass. Then it is committed with trailers that trace it back to its intent and assumptions.

It ships as one binary, `ktb`. That binary is both an MCP server with nine tools and a CLI with those nine commands and ten more.

## Quick start

```sh
curl -fsSL https://build.ktesio.dev/install.sh | sh    # macOS and Linux
irm https://build.ktesio.dev/install.ps1 | iex         # Windows PowerShell
```

The script upgrades a `ktb` already on your PATH the way it was installed. Otherwise it uses Homebrew if you have it and the tap has `ktb`, else the prebuilt binary from GitHub Releases, checked against the release's `SHA256SUMS` and installed without sudo to `~/.local/bin` (Windows: `%LOCALAPPDATA%\Programs\ktb`, added to your user PATH). Where no binary fits (musl, glibc older than 2.35) it builds from crates.io with cargo.

Options: `--method brew|binary|cargo`, `--version vX.Y.Z` and `--dir DIR`, passed as `curl -fsSL https://build.ktesio.dev/install.sh | sh -s -- --method cargo`, or the variables `KTB_INSTALL_METHOD`, `KTB_VERSION` and `KTB_INSTALL_DIR`, which are the only form on Windows. `KTB_DOWNLOAD_URL` points at a mirror.

Or let your coding agent do it. Tell it:

```text
Install Ktesio Build from https://build.ktesio.dev/install.md
```

[install.md](https://build.ktesio.dev/install.md) is a short guide written for agents. The agent checks that its host is supported, runs the script above for your OS, then `ktb init` and `ktb doctor` in your repo, and tells you what it did. It asks you before it installs Rust or writes a user-level file. The same text is at `/install.txt`.

Or install by hand:

```sh
brew install ktesio/tap/ktb     # macOS and Linux, once the tap has the formula
cargo install ktesio-build      # from crates.io, builds from source
```

Or download the archive for your platform from [Releases](https://github.com/Ktesio/build/releases) and put `ktb` on your PATH. Builds cover Linux (x86_64, arm64; glibc 2.35+), macOS (arm64, x86_64) and Windows (x86_64). To build this checkout: `cargo install --path crates/ktesio-cli`.

`ktb update` installs a newer version the same way and, run inside a repo, refreshes that repo's skills and agents. In a repo it hasn't refreshed, `ktb` says so until you run `ktb init` there. On a terminal `ktb` tells you once a day when a newer version is out. Agent runs never check; `KTESIO_NO_UPDATE_CHECK=1` turns it off. See [Updating](https://build.ktesio.dev/docs/getting-started/#updating). To hold a repo at one version, [pin it with mise](https://build.ktesio.dev/docs/getting-started/#pinning-a-version-for-a-repo).

The command was called `ktesio` before 0.1. To upgrade a repo, run `ktb init`: it points the MCP entries at `ktb`, and `ktb doctor` flags any that still start `ktesio`.

```sh
cd your-repo
ktb init      # detects your hosts; writes ktesio.toml, skills, agents, MCP entries and the AGENTS.md rules
ktb doctor    # what each host can do here, and the fallback when it can't
```

Then, in your agent:

| Skill (Claude Code `/name`, Codex `$name`) | Use it to |
| --- | --- |
| `ktb-build` | build any unit of work: plan it into tasks, run each on its tier, verify and commit |
| `ktb-shape` | turn a new product or big feature into intents with acceptance checks |
| `ktb-digest` | see what was built, which assumptions to settle, and cost by tier |
| `ktb-check` | find records that drifted from the code |
| `ktb-sync` | refresh the index after edits, a pull or a branch switch |
| `ktb-migrate` | import an existing BMAD or SpecKit repo |
| `ktb-learn` | turn repeated procedures into skills |
| `ktb-help` | ask what to run next |

`init` also keeps a short Ktesio Build block in `AGENTS.md` (and an `@AGENTS.md` import in `CLAUDE.md` for Claude Code). It tells every session to use `ktb-build` for code changes and the ktesio tools for context, so sessions don't drift to direct edits or another workflow. The MCP server sends the same rule as its `instructions`. `ktb doctor` reports a missing or stale block, and BMAD or SpecKit skills installed next to Ktesio Build. While `AGENTS.md` or `CLAUDE.md` still has a BMAD or SpecKit workflow block, the Ktesio Build block defers to it until `ktb-migrate` finishes. Only the text between the markers is managed; the rest of the file is yours, and `ktb verify` fails a task that removed the block.

Commands find the repo by walking up to the nearest `ktesio.toml`, but never past the enclosing git repo's root. Running `init` again is safe: it rewrites only files whose content changed, and it keeps your edits to `ktesio.toml`. With no `--host`, it covers the hosts already in `ktesio.toml` and any it detects. User-level files, such as Codex tier profiles in `~/.codex/`, are written only after you confirm, or with `--yes`. Inside a host, `init` never prompts.

## Supported hosts

| Host | Skills | Tier routing | MCP entry |
| --- | --- | --- | --- |
| Claude Code | `.claude/skills/<name>`, symlinked to `.agents/skills/<name>` | `.claude/agents/ktb-{fast,balanced,deep,triage,review}.md`, with `model` and `effort` | `.mcp.json` |
| Codex | `.agents/skills/<name>` | `~/.codex/ktb-{fast,balanced,deep}.config.toml`, used as `codex exec --profile ktb-fast` | `.codex/config.toml` (loaded for trusted projects) |
| GitHub Copilot CLI | `.agents/skills/<name>` | `.github/agents/ktb-*.agent.md`; headless `copilot -p --model M --effort E` | `.mcp.json` |
| ZCode | `.agents/skills/<name>` | `.zcode/agents/ktb-*.md`, with `model` and `effort` | `.agents/mcp.json` |

The `.codex/config.toml` entry pre-approves the ktesio tools, since `codex exec` refuses MCP calls that need approval. If a commit deleted that file, `ktb init` with no `--host` and `ktb update` leave it deleted and show it as `skipped` with that commit; `ktb init --host codex` writes it back.

T3 Code drives Claude Code or Codex underneath, so a repo set up for those works in T3 Code as is.

## Commands

```
ktb init [--host auto|claude|codex|copilot|zcode[,..]] [--yes] [--dry-run]
ktb doctor
ktb status [--left [--skip N]]
ktb recall [ID..] [--kind K] [--text Q] [--from ID [--edge REL] [--depth N]] [--full] [--limit N] [--skip N]
ktb record KIND --title T [--link REL:ID].. [--supersedes ID].. [--fresh] [--path P].. [--tag T].. [--subject S] [--ref R] [--source S]
           [--confidence 0-1 --leash N] [--check CMD --severity error|warn] < body
ktb record intent --supersedes ID --state open|in-progress|on-hold|done
ktb sync [--full]
ktb pack [TASK|ID] [--file F].. [--id ID].. [--tier fast|balanced|deep]
ktb plan [--file F] < plan.json
ktb plan --close SLICE
ktb verify TASK [--commit [--tracked] [--message TEXT]] [--tokens N]
ktb run [SLICE|TASK] [--host claude|codex|copilot|zcode] [--dry-run]
ktb run --intent ID (--max-usd N | --max-tokens N) [--host H] [--dry-run] [--reset-spend]
ktb run --answer keep|pause|kill|continue|redo [RUN]
ktb check [--all | --scope touched|all]
ktb digest [--since D] [--peek]
ktb accept ASM [--note T]
ktb reject ASM [--note T] [--revert]
ktb import [--from bmad|speckit] [--dry-run] [--cleanup] [--force] [--only PATH]...
ktb report
ktb share
ktb update [--dry-run]
ktb mcp
```

`ktb <command> --help` prints that command's lines. Output is JSON when stdout isn't a terminal, or with `--json`. On a terminal it's one short screen. Exit codes: 0 ok, 1 a check failed, 2 usage error, 3 environment problem (run `ktb doctor`).

## Documentation

The docs live at [build.ktesio.dev](https://build.ktesio.dev); their source is in [`docs/`](docs/content/docs/).

| Read | For |
| --- | --- |
| [Getting started](https://build.ktesio.dev/docs/getting-started/) | install, set up a repo, the skills, a first build, updating and pinning |
| [How it works](https://build.ktesio.dev/docs/how-it-works/) | the four steps: plan, guard, run, settle |
| [Records](https://build.ktesio.dev/docs/records/) | the `.ktesio/` format: record kinds, fields, links and tags |
| [Context packs](https://build.ktesio.dev/docs/context/) | what `sync` indexes, what a pack contains and how it is cut to a budget |
| [Routing and learning](https://build.ktesio.dev/docs/routing/) | how a task gets its tier and how routing learns from outcomes |
| [Planning and the guard](https://build.ktesio.dev/docs/planning/) | what `plan` takes and returns, re-planning, and which calls ask you |
| [Verification and review](https://build.ktesio.dev/docs/verification/) | what `verify` runs, what a commit holds, merges and review lenses |
| [Headless and goal runs](https://build.ktesio.dev/docs/run/) | `ktb run` for a slice or a whole goal, and what happens at the cap |
| [Budgets and cost](https://build.ktesio.dev/docs/budgets/) | token budgets, spend caps, and cost per merged change with `ktb report` |
| [Status, digest and settling](https://build.ktesio.dev/docs/status/) | the next step, what's left, the digest, and settling assumptions |
| [Work as a team](https://build.ktesio.dev/docs/teams/) | what to commit, reviewing records, one config, one `ktb` version, shared routing |
| [Migrate from BMAD or SpecKit](https://build.ktesio.dev/docs/migrate/) | what `ktb import` reads, what maps to what, and cleanup |
| [CLI](https://build.ktesio.dev/docs/cli/) | every command, flag and exit code |
| [Configuration](https://build.ktesio.dev/docs/configuration/) | every `ktesio.toml` table and key, and the environment variables |
| [For agents](https://build.ktesio.dev/docs/agents/) | the MCP tools, their JSON, and the plan input |
| [Hosts](https://build.ktesio.dev/docs/hosts/) | the four hosts, what `init` writes, and what each host can and can't do |
| [Storage and search](https://build.ktesio.dev/docs/search/) | internals: the SQLite index, the search pipeline and the measurements |
| [Development](https://build.ktesio.dev/docs/development/) | crate layout, budgets checked in CI, tests, fixtures and releases |
| [Benchmarks](https://build.ktesio.dev/docs/benchmarks/) | Ktesio Build vs SpecKit vs BMAD vs plain Claude Code, by date and version |

## Benchmarks

Two chained features in a 177k-line Rust workspace, scored by hidden tests:

| Flow | Passed | Cost |
| --- | --- | --- |
| Ktesio Build | 2/2 | $5.53 |
| plain Claude Code | 2/2 | $5.93 |
| SpecKit | 2/2 | $13.81 |
| BMAD | 2/2 | $17.94 |

On very small repos, plain Claude Code is cheaper. See [docs/benchmarks](https://build.ktesio.dev/docs/benchmarks/) for every run, the method and the caveats.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Report vulnerabilities privately, as [SECURITY.md](SECURITY.md) describes.

## License

Apache-2.0. See [LICENSE](LICENSE).
