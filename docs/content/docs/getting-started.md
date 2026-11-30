---
title: "Getting started"
description: "Install ktb, set up a repo, and the skills, hosts and commands you get."
weight: 5
---

## Install

```sh
curl -fsSL https://build.ktesio.dev/install.sh | sh    # macOS and Linux
irm https://build.ktesio.dev/install.ps1 | iex         # Windows PowerShell
```

The script upgrades a `ktb` already on your PATH the way it was installed. Otherwise it uses Homebrew if you have it and the tap has `ktb`, else the prebuilt binary from GitHub Releases, checked against the release's `SHA256SUMS` and installed without sudo to `~/.local/bin` (Windows: `%LOCALAPPDATA%\Programs\ktb`, added to your user PATH). Where no binary fits (musl, glibc older than 2.35) it builds from crates.io with cargo. Until the first public release, the script always builds from crates.io with cargo, which needs [Rust](https://rustup.rs).

Options: `--method brew|binary|cargo`, `--version vX.Y.Z` and `--dir DIR`, passed as `curl -fsSL https://build.ktesio.dev/install.sh | sh -s -- --method cargo`, or the variables `KTB_INSTALL_METHOD`, `KTB_VERSION` and `KTB_INSTALL_DIR`, which are the only form on Windows. `KTB_DOWNLOAD_URL` points at a mirror.

Or let your coding agent do it. Tell it:

```text
Install Ktesio Build from https://build.ktesio.dev/install.md
```

[install.md](https://build.ktesio.dev/install.md) is a short guide written for agents. The agent checks that its host is supported, runs the script above for your OS, then `ktb init` and `ktb doctor` in your repo, and tells you what it did. It asks you before it installs Rust or writes a user-level file. The same text is at `/install.txt`.

Or install by hand:

```sh
brew install ktesio/tap/ktb     # macOS and Linux, from the first public release
cargo install ktesio-build      # from crates.io, builds from source
```

Or download the archive for your platform from [Releases](https://github.com/Ktesio/build/releases) and put `ktb` on your PATH. Builds cover Linux (x86_64, arm64; glibc 2.35+), macOS (arm64, x86_64) and Windows (x86_64). To build this checkout: `cargo install --path crates/ktesio-cli`.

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

Commands find the repo by walking up to the nearest `ktesio.toml`, but never past the enclosing git repo's root, so a clone inside another Ktesio Build repo is its own repo. Running `init` again is safe: it rewrites only files whose content changed, and it keeps your edits to `ktesio.toml`. With no `--host`, it covers the hosts already in `ktesio.toml` and any it detects. User-level files, such as Codex tier profiles in `~/.codex/`, are written only after you confirm, or with `--yes`. Inside a host, `init` never prompts.

Up to 0.0.3, skills and agents were named `kb-*`. `init` removes the `kb-*` skills, links, agents and Codex profiles it wrote earlier; a skill folder loses only its `SKILL.md`, so files you added stay. It does so in a run that covers every host in `ktesio.toml`, as `ktb init` with no `--host` is. A run for only some of them removes Claude Code's own `kb-*` links and agents when Claude Code is one of them and leaves the rest, because the old skills and agents call each other by name. The Codex profiles in `~/.codex/` go only when Codex is in the run. What stays shows as `skipped` with the reason. `ktb doctor` lists any still there as `old names`.

## Updating

```sh
ktb update            # install the latest ktb the way this one was installed
ktb update --dry-run  # say what's newer and what update would run
```

Skills, agents and the `AGENTS.md` rules are files in each repo, so a new `ktb` doesn't change them by itself. Run inside a repo, `ktb update` refreshes that repo too: it runs the new binary's `ktb init` for the hosts in `ktesio.toml` and reports what changed (`repo` in the JSON reply, with the files in `repo.files`). It also does this when `ktb` is already the latest and the repo is behind. `ktb update --dry-run` writes nothing: it asks this `ktb`'s `init` what it would change and lists the files the same way. When a newer `ktb` would be installed first, that one's `init` does the refresh and may change more. User-level files, such as Codex tier profiles, still need `ktb init --yes`, and under `sudo` it leaves the repo alone.

In your other repos, `ktb` says when the installed files are behind. `status` carries a `skills` line, so your agent sees it; `ktb doctor` shows an `installed files` row, which names the files `ktb init` would change (the first four and a count of the rest); and on a terminal, other commands print one line on stderr. Run `ktb init` there; `ktb init --dry-run` lists what it changes first. Piped output and `ktb mcp` are unchanged.

`init` records what it installed in `.ktesio/installed`: the `ktb` version and a hash of the packaged skills, agents and rules. Commit it with them. The check reads only that file, and the hash changes only when the packaged files do, so a release that leaves them alone asks nothing of you. The stamp means every host in `ktesio.toml` has this `ktb`'s files: an `init` with `--host` that leaves some of them out writes it only when those hosts have nothing to change (a `.codex/config.toml` deleted in a commit counts as nothing), and otherwise its `.ktesio/installed` step names the hosts behind and the `ktb init --host` that brings them up. An `init` that covers them, or the refresh `ktb update` runs, still writes its own version over an older one, without calling the files stale, so the stamp names the newest `ktb` that wrote or checked them; a newer version with the same hash stays. When a teammate's newer `ktb` wrote the files, the message says to run `ktb update` instead, and `ktb init` from the older `ktb` stops before it writes older files over them (delete `.ktesio/installed` to install them anyway). `init` also never writes through a symlink that leads out of the repo.

After `ktb update`, restart your agent sessions: a session keeps the `ktb mcp` server it started, and the instructions that server sent, until it ends. When a repo's files are from a newer `ktb` than a session's server, `status` in that session says to update if the `ktb` on PATH is older too, then to restart.

`ktb update` finds how `ktb` was installed from where the running binary lives:

| Binary in | Method | Update runs |
| --- | --- | --- |
| a Homebrew `Cellar` | brew | `brew upgrade ktb` |
| `$CARGO_HOME/bin` (default `~/.cargo/bin`) | cargo | `cargo install --locked ktesio-build@X.Y.Z` |
| a mise `installs` folder | mise | nothing; it exits 3 and says to change the pin (see [Pinning a version](#pinning-a-version-for-a-repo)) |
| a cargo `target/` folder | source | nothing; it exits 3 with the command to rebuild |
| anywhere else, such as `~/.local/bin` | binary | replaces `ktb` in place |

For a binary it downloads `ktb-vX.Y.Z-<target>` from the GitHub release, checks it against the release's `SHA256SUMS`, runs it once to confirm the version, and swaps it in with one rename, so a failed download never leaves a broken `ktb`. The folder must be writable by you. Downloads are https only. After brew or cargo it checks that the new version is installed, since the Homebrew formula can lag a release by a few minutes. It never prompts, so it is safe in scripts.

On a terminal, `ktb` also tells you once a day when a newer version is out. It checks at most once a day, in the background, so no command waits on the network. Runs that agents make (output piped, inside Claude Code or Codex, or `ktb mcp`) never check. `KTESIO_NO_UPDATE_CHECK=1` (any value but empty or `0`) turns the check off, and it is off when `CI` is set. The latest version comes from the crates.io index, which every release reaches after its binaries; yanked versions and pre-releases are skipped (pre-releases count if you run one).

### Pinning a version for a repo

`ktb` has no version setting of its own: by the time it runs, the binary is already chosen. To have every machine and CI job in a repo run the same `ktb`, pin it with a tool manager. With [mise](https://mise.jdx.dev), in the repo's `mise.toml`:

```toml
[tools]
"github:Ktesio/build" = "0.0.11"
```

`mise install` downloads that release's binary. To move the pin, change the version, run `mise install` and then `ktb init`, and commit `mise.toml` with the refreshed files and `.ktesio/installed`, which names the `ktb` that wrote them. When a teammate has moved the pin, your `ktb` says the skills are from a newer `ktb`: run `mise install`. `ktb update` leaves a `ktb` that mise installed alone, since replacing it would break the pin: it says how to move the pin, and the daily notice of a newer version stays quiet.

## Supported hosts

| Host | Skills | Tier routing | MCP entry |
| --- | --- | --- | --- |
| Claude Code | `.claude/skills/<name>`, symlinked to `.agents/skills/<name>` | `.claude/agents/ktb-{fast,balanced,deep,triage,review}.md`, with `model` and `effort` | `.mcp.json` |
| Codex | `.agents/skills/<name>` | `~/.codex/ktb-{fast,balanced,deep}.config.toml`, used as `codex exec --profile ktb-fast` | `.codex/config.toml` (loaded for trusted projects) |
| GitHub Copilot CLI | `.agents/skills/<name>` | `.github/agents/ktb-*.agent.md`; headless `copilot -p --model M --effort E` | `.mcp.json` |
| ZCode | `.agents/skills/<name>` | `.zcode/agents/ktb-*.md`, with `model` and `effort` | `.agents/mcp.json` |

The `.codex/config.toml` entry pre-approves the ktesio tools, since `codex exec` refuses MCP calls that need approval. If a commit deleted that file, `ktb init` with no `--host` and `ktb update` leave it deleted and show it as `skipped` with that commit, and `ktb doctor`'s Codex `mcp client` row names the commit; `ktb init --host codex` writes it back.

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

Next: [How it works](@/docs/how-it-works.md).
