---
title: "Getting started"
description: "Install ktb, set up a repo, run a first build, and keep ktb up to date."
weight: 10
extra:
  group: "start"
---

This page takes you from a machine without `ktb` to a first verified commit: install, set up a repo, build one change, then keep `ktb` current. Choose one of the [supported hosts](@/docs/hosts.md) to see which files it needs and whether it can run tasks headlessly.

## Install

```sh
curl -fsSL https://build.ktesio.dev/install.sh | sh    # macOS and Linux
irm https://build.ktesio.dev/install.ps1 | iex         # Windows PowerShell
```

Both scripts check the first `ktb` on your PATH and the binary destination. If either is in a `shims` folder or a mise `installs` folder (including under `MISE_DATA_DIR`), the script stops before downloading anything. Update a shim with its version manager. For mise, [change the pin](#pinning-a-version-for-a-repo) in `mise.toml` and run `mise install`.

Otherwise the script picks the method for the machine, in this order:

1. The method that installed the `ktb` already on your PATH, so a rerun upgrades it.
2. Homebrew, if you have `brew` and the tap has `ktb`.
3. The prebuilt binary from GitHub Releases, checked against the release's `SHA256SUMS` and installed without sudo to `~/.local/bin` (Windows: `%LOCALAPPDATA%\Programs\ktb`, added to your user PATH).
4. A cargo build from crates.io, where no binary fits (musl, or glibc older than 2.35).

To choose yourself, pass an option:

| Flag | Variable | Effect |
| --- | --- | --- |
| `--method` | `KTB_INSTALL_METHOD` | `brew`, `binary` or `cargo`: skip detection and use that method |
| `--version` | `KTB_VERSION` | install `vX.Y.Z` in place of the latest release |
| `--dir` | `KTB_INSTALL_DIR` | where the binary goes, for the binary method (default `~/.local/bin`) |
| `--require-provenance` | `KTB_REQUIRE_PROVENANCE` | fail closed if `gh` is not installed to verify release provenance |
| none | `KTB_DOWNLOAD_URL` | download release archives from a mirror |

When `gh` is on your `PATH`, both `install.sh` and `install.ps1` verify the downloaded archive with `gh attestation verify` against `Ktesio/build`, `.github/workflows/release.yml`, and `refs/heads/main` (or `refs/tags/vX.Y.Z`) and fail closed on any mismatch. Without `gh`, they verify `SHA256SUMS` unless `--require-provenance` or `KTB_REQUIRE_PROVENANCE=1` is set.

Starting with v0.0.40, the installers pass the release’s `provenance.jsonl` bundle to `gh`. If the bundle is missing, as on v0.0.39, `gh` needs to fetch the attestation from GitHub. Run `gh auth status` and sign in with `gh auth login` if needed before installing an older binary. An existing v0.0.39 installation can run `ktb update` directly.

Flags go after `sh -s --`, as in `curl -fsSL https://build.ktesio.dev/install.sh | sh -s -- --method cargo`. On Windows, set the variables (`KTB_REQUIRE_PROVENANCE=1`, etc.) or pass `-RequireProvenance` when invoking the downloaded script directly. It copies the new binary beside `ktb.exe` before moving the old one aside. If the final rename fails, it restores the old binary.

### Let your agent install it

Tell your coding agent:

```text
Install Ktesio Build from https://build.ktesio.dev/install.md
```

[install.md](https://build.ktesio.dev/install.md) is a short guide written for agents. The agent checks that its host is supported, runs the script above for your OS, then runs `ktb init` and `ktb doctor` in your repo, and tells you what it did. It asks you before it installs Rust or writes a user-level file. The same text is at `/install.txt`.

### Install by hand

```sh
cargo install ktesio-build      # from crates.io, builds from source
brew install ktesio/tap/ktb     # macOS and Linux
```

You can also download the archive for your platform from [Releases](https://github.com/Ktesio/build/releases) and put `ktb` on your PATH. Builds cover Linux (x86_64, arm64; glibc 2.35+), macOS (arm64, x86_64) and Windows (x86_64). `cargo install` needs Rust 1.90 or newer: run `rustup update` if it says your rustc is too old. To build a checkout of the repository, run `cargo install --path crates/ktesio-cli`.

### Verify a download

Each release archive carries a build provenance attestation: a Sigstore signature naming the repository, workflow, branch and commit that built it. Releases after v0.0.22 attest `SHA256SUMS` too; v0.0.22 and earlier attest only the archives. Download `provenance.jsonl` beside the archive from the same release and run the [GitHub CLI](https://cli.github.com).

```sh
gh attestation verify ktb-v0.0.44-x86_64-unknown-linux-gnu.tar.gz --bundle provenance.jsonl --repo Ktesio/build \
  --signer-workflow Ktesio/build/.github/workflows/release.yml --source-ref refs/heads/main
```

It exits 0 when the file is unchanged and the release workflow built it on `main`. With `--repo` alone, any workflow run in the repository passes, a pull request's included. A release made by pushing a tag by hand was built on `refs/tags/vX.Y.Z`: pass that as `--source-ref`. For other install methods:

- **mise**: the `github:` backend checks the archive's attestation on `mise install` when there is one (setting `github.github_attestations`, on by default).
- **Homebrew**: the formula pins the checksums of the same archives. To check by hand, run `brew fetch ktesio/tap/ktb`, then the command above on `"$(brew --cache ktesio/tap/ktb)"`.
- **cargo**: `cargo install` builds from the crates.io source, which the same release workflow publishes through crates.io trusted publishing. There is no binary to attest.

## Set up a repo

```sh
cd your-repo
ktb init      # detects your hosts; writes ktesio.toml, skills, agents, MCP entries and the AGENTS.md rules
ktb doctor    # what each host can do here, and the fallback when it can't
```

`ktb init` writes `ktesio.toml`, `.ktesio/`, skills, host-specific files and a marked block in `AGENTS.md`. Review and commit the repo changes. Codex tier profiles and the MCP settings for Antigravity and Windsurf live in your home directory. Preview them with `ktb init --dry-run` before allowing user-level changes with `--yes`. Aider uses the CLI directly.

Running `init` again is safe: it rewrites only files whose content changed, and it keeps your edits to `ktesio.toml`. After writing its files, `init` fetches the embedding model once per machine (about 30 MB); when it can't, it says so in an `embeddings` note and still succeeds, and `ktb sync` fetches it later. [Hosts](@/docs/hosts.md#what-init-writes) lists every file for each host.

`ktb doctor` exits 0 when the global checks pass. Check `ready` for your host in `ktb doctor --json` too. Exit 3 means the `config`, `on PATH`, `mcp server`, `git` or `records in git` row is `no`, or the `index` row says the cache is damaged or a newer `ktb` made it: fix that row and run it again. A row that says `partial` is fine. Its `fallback` says what Ktesio Build does instead.

Then restart your host session, so it loads the skills and the MCP server. Claude Code asks once to approve the `ktesio` server. Codex loads `.codex/config.toml` only in a project you trust.

## The ten skills

You drive Ktesio Build from your agent, through skills. In Claude Code a skill is `/name`. In Codex it is `$name`.

| Skill | Use it to |
| --- | --- |
| `ktb-workflow` | choose work items, scope, evidence, budget and permissions |
| `ktb-build` | build any unit of work: plan it into tasks, run each on its tier, verify and commit |
| `ktb-shape` | turn a new product or big feature into intents with acceptance checks |
| `ktb-digest` | see what was built, which assumptions to settle, and cost by tier |
| `ktb-check` | find records that drifted from the code |
| `ktb-sync` | refresh the index after edits, a pull or a branch switch |
| `ktb-migrate` | import an existing BMAD or SpecKit repo |
| `ktb-learn` | turn repeated procedures into skills |
| `ktb-pivot` | change direction mid-build: supersede, close or re-plan, revert only what you name |
| `ktb-help` | ask what to run next |

Every skill calls `ktb` commands, and you can run those yourself. [CLI](@/docs/cli.md) lists them.

## Your first build

Start any code change with `ktb-build` and say what you want. An example, in Claude Code:

```text
/ktb-build add a --since flag to the export command
```

The skill then walks the four steps: plan, guard, run, settle.

1. **Plan.** It asks `ktb pack` for the context the change needs, splits the change into small tasks with a check each, and sends them to `ktb plan`. `plan` picks a model tier for each task.
2. **Guard.** If a choice is costly to get wrong, you get one card with lettered options; the agent asks its questions with the host's question tool, else shows the card. Answer it. Each answer is recorded as a decision, so the next change doesn't ask again. Cheap choices are recorded as assumptions.
3. **Run.** Each task runs on its tier. `ktb verify` then runs the task's check and the repo's tests, and makes one commit per task with trailers such as `Ktesio-Task:` and `Ktesio-Intent:`.
4. **Settle.** The skill ends with the digest: the commits it made, the assumptions waiting for you and the tokens spent by tier. Settle each assumption with `ktb accept` or `ktb reject`.

[How it works](@/docs/how-it-works.md) covers each step. For work bigger than one change, shape it first with `ktb-shape`. When you change direction mid-build, run `ktb-pivot`: see [Change direction mid-build](@/docs/planning.md#change-direction-mid-build). When you don't know what to run, ask `ktb-help`, or run `ktb status`: its `next` names one action and the command for it.

If the repo already uses BMAD or SpecKit, run `ktb-migrate` before the first build. See [Migrate from BMAD or SpecKit](@/docs/migrate.md).

## Updating

```sh
ktb update            # install the latest ktb the way this one was installed
ktb update --dry-run  # preview an upgrade or rollback
ktb update --init     # also refresh this repo's skills and agents
```

Each repo tracks its skills, agents and `AGENTS.md` rules. Choose when to change them.

- `ktb update --dry-run` previews an upgrade or rollback with the running version’s `init`. It can refresh the version-check cache and leaves the binary and repo unchanged. The version you install may change more files.
- `ktb update` updates the binary. In a repo it also checks the hosts in `ktesio.toml` and lists the changes that `ktb init` would make (`repo.files` and `repo.next` in JSON). It checks for stale files even when the binary is current.
- `ktb update --init` also applies the changes on your current branch. Review and commit them. Under `sudo`, it leaves the repo alone. User-level files such as Codex tier profiles still need `ktb init --yes`.

In your other repos, `ktb` says when the installed files are behind. `status` carries a `skills` line, so your agent sees it; `ktb doctor` shows an `installed files` row, which names the files `ktb init` would change (the first four and a count of the rest); and on a terminal, other commands print one line on stderr. Run `ktb init` there; `ktb init --dry-run` lists what it changes first. Piped output and `ktb mcp` are unchanged.

`init` records what it installed in `.ktesio/installed`: the `ktb` version and a hash of the packaged skills, agents and rules. Commit it with them. The check reads only that file, and the hash changes only when the packaged files do, so a release that leaves them alone asks nothing of you. The stamp means every host in `ktesio.toml` has this `ktb`'s files: an `init` with `--host` that leaves some of them out writes it only when those hosts have nothing to change (a `.codex/config.toml` deleted in a commit counts as nothing), and otherwise its `.ktesio/installed` step names the hosts behind and the `ktb init --host` that brings them up. An `init` that covers them, or the refresh `ktb update --init` runs, still writes its own version over an older one, without calling the files stale, so the stamp names the newest `ktb` that wrote or checked them; a newer version with the same hash stays. When a teammate's newer `ktb` wrote the files, the message says to run `ktb update` instead, and `ktb init` from the older `ktb` stops before it writes older files over them (delete `.ktesio/installed` to install them anyway). `init` also never writes through a symlink that leads out of the repo.

When upgrading to 0.0.44, preview the workflow skill and host instructions with `ktb init --dry-run`. Review the changes, run `ktb init` and `ktb sync`, then restart your agent sessions. Use `ktb doctor --json` to check the installation. Reissue controlled approvals from fresh inspection snapshots. When upgrading from before 0.0.43, also refresh operator policy for [live readiness](@/docs/workflow.md#check-a-live-action).

For work in progress, [select the original intent](@/docs/workflow.md#see-whether-the-outcome-advanced) with `ktb workflow focus INTENT` and record the latest proven milestone. Earlier activity needs explicit evidence. Focused headless runs can fetch [current API prices](@/docs/workflow.md#estimate-model-use-from-current-prices) for reported model usage. Set `KTESIO_NO_PRICE_FETCH=1` to disable those lookups.

Before selecting a [work item destination](@/docs/work-items.md), set up [controlled execution](@/docs/workflow.md). Saving a choice, including `none`, requires a runner for subsequent task execution and verification.

When upgrading from 0.0.39, run `ktb sync` to rebuild the index with import information. Your run history stays in place. Use the same version in every session sharing a checkout. See [Two versions on one cache](@/docs/search.md#two-versions-on-one-cache).

After `ktb update`, restart your agent sessions: a session keeps the `ktb mcp` server it started, and the instructions that server sent, until it ends. Once the server sees that a newer `ktb` was installed or wrote the repo's index, every tool reply names both versions and says to restart, and the tools that write are refused until you do (see [Hosts](@/docs/hosts.md#what-init-writes)). When only the repo's committed files are from a newer `ktb`, the note says to run `ktb update` first, and nothing is refused. A `ktesio.toml` field the session's older `ktb` does not know fails with toml's `unknown field` error plus a hint to run `ktb update` and restart; `ktb` releases before this one print the bare error.

When an install is needed, `ktb update` chooses the method from the location of the running binary.

| Binary in | Method | Update runs |
| --- | --- | --- |
| a Homebrew `Cellar` | brew | `brew upgrade ktb` |
| `$CARGO_HOME/bin` (default `~/.cargo/bin`) | cargo | `cargo install --locked ktesio-build@X.Y.Z` |
| a mise `installs` folder | mise | nothing; it exits 3 and says to change the pin (see [Pinning a version](#pinning-a-version-for-a-repo)) |
| a cargo `target/` folder | source | nothing; it exits 3 with the command to rebuild |
| anywhere else, such as `~/.local/bin` | binary | replaces `ktb` in place |

Starting with 0.0.40, the binary updater downloads the release archive and `SHA256SUMS` over HTTPS, checks the archive's SHA-256 against `SHA256SUMS`, and verifies the release's Sigstore build provenance attestation in-process before extracting or executing the new binary. It checks the Fulcio certificate chain and Rekor transparency log proof against a curated Sigstore Public Good trusted root compiled into `ktb`, and requires the attestation to match `Ktesio/build`, `.github/workflows/release.yml`, and `refs/heads/main` (or `refs/tags/vX.Y.Z` for a hand-pushed tag) for both the archive and `SHA256SUMS`. No GitHub CLI or login is required; `ktb update` fetches `provenance.jsonl` beside the release assets and falls back to GitHub's public Attestations API for earlier releases. Only `curl` and HTTPS access are needed.

If provenance proof is missing, invalid, unavailable, or for another file, repository, workflow, or ref, `ktb update` installs nothing, exits 3, explains why, and leaves the installed binary and repository intact. To recover from a failed check:

- **Transient fetch or rate-limit failure**: wait a moment and run `ktb update` again.
- **Root rotation before your `ktb` updated**: run `ktb update --refresh-roots` (or let `ktb update` refresh automatically via Sigstore TUF) to verify signed TUF root/targets chains and cache the rotated trusted roots. For air-gapped recovery, pass a reviewed trusted root file via `KTESIO_PROVENANCE_ROOT=/path/to/trusted_root.json ktb update`.
- **Persistent mismatch or offline verification**: verify the download by hand with `gh attestation verify` (see [Verify a download](#verify-a-download)), or switch to Homebrew, Cargo, or mise. Do not install an unverified archive.

After provenance passes, `ktb update` unpacks the archive and gives the new binary 10 seconds to report its version. On Unix one rename replaces the binary. On Windows the updater first renames the running executable. The install folder must be writable.

A transfer below 1 KB/s for 30 seconds stops. A later binary update removes temporary update folders older than an hour. After Homebrew or Cargo runs, `ktb update` checks the installed version. The Homebrew formula can lag a release by a few minutes.

If the maintainer yanked your version on crates.io, `ktb update` selects the newest eligible version and reports `withdrawn: true`. Homebrew can upgrade to a newer version. If you need to go back to an older one, binary and Cargo installs roll back automatically. Homebrew prints the manual steps and exits 3. A rollback includes a `note` about what each repo may need.

- The older `ktb` may refuse the index the newer one wrote: `ktb sync --full` in that repo rebuilds it ([Two versions on one cache](@/docs/search.md#two-versions-on-one-cache)).
- If `ktb init` refuses to replace files from the withdrawn version, run `ktb update --init` in that repo. For manual recovery, first confirm that `.ktesio/installed` names the withdrawn version. Only then delete that file and run `ktb init`. Review and commit the refreshed files.

On a terminal, `ktb` also tells you once a day when a newer version is out, or when yours was withdrawn. The version check runs in the background at most once a day. Runs that agents make (output piped, inside Claude Code or Codex, or `ktb mcp`) never check. `KTESIO_NO_UPDATE_CHECK=1` (any value but empty or `0`) turns the check off, and it is off when `CI` is set. The latest version comes from the crates.io index, which every release reaches after its binaries; yanked versions and pre-releases are skipped (pre-releases count if you run one).

### Pinning a version for a repo

`ktb` has no version setting of its own: by the time it runs, the binary is already chosen. To have every machine and CI job in a repo run the same `ktb`, pin it with a tool manager. With [mise](https://mise.jdx.dev), in the repo's `mise.toml`:

```toml
[tools]
"github:Ktesio/build" = "0.0.44"
```

`mise install` downloads that release's binary. To move the pin, change the version, run `mise install` and then `ktb init`, and commit `mise.toml` with the refreshed files and `.ktesio/installed`, which names the `ktb` that wrote them. When a teammate has moved the pin, your `ktb` says the skills are from a newer `ktb`: run `mise install`. `ktb update` leaves a `ktb` that mise installed alone, since replacing it would break the pin: it says how to move the pin, and the daily notice of a newer version stays quiet (the one about a withdrawn version does not).

## Next

- [How it works](@/docs/how-it-works.md): the four steps in detail.
- [Hosts](@/docs/hosts.md): what `init` writes and what each host can do.
- [CLI](@/docs/cli.md): every command, flag and exit code.
- [Work as a team](@/docs/teams.md): what to commit and how to keep every clone on the same `ktb`.

## Controlled work

Use [the workflow guide](@/docs/workflow.md) before writes. Choose a [work item destination](@/docs/work-items.md), including none. After a timeout, [inspect verification](@/docs/verification-recovery.md) before retrying.
