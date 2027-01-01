---
title: "Development"
description: "For contributors: the crate layout, the checks and budgets CI enforces, coverage, fixtures and how a release is cut."
weight: 82
extra:
  group: "internals"
---

This page is for people who change Ktesio Build itself: where the code lives, what CI checks, and how a release is cut. `CONTRIBUTING.md` in the repository root has the rules for pull requests.

## Layout

```text
crates/ktesio-model   record types, the .ktesio/ format, ktesio.toml, status / recall / record
crates/ktesio-hosts   host and model detection, installers, capability tables, headless runners;
                      packages/ holds the skills and agent definitions, one source for every host
crates/ktesio-store   the SQLite cache: files, symbols, edges, records, FTS5, vectors, outcomes
crates/ktesio-index   tree-sitter and pure-Rust polyglot extraction, import-graph edges and incremental sync
crates/ktesio-embed   local static embeddings, model fetch and conversion
crates/ktesio-context context packs and hybrid search
crates/ktesio-guard   plan: routing, cost of being wrong, ask / probe / assume, team learning
crates/ktesio-verify  verify, check, digest, accept / reject, rollback lists, command detection
crates/ktesio-mcp     MCP server over stdio
crates/ktesio-cli     the ktb binary (package ktesio-build): commands, run, import, report
bench/                end-to-end fixtures with hidden acceptance tests
scripts/              benchmarks and budget checks
```

Ktesio Build records its own design decisions in `.ktesio/decisions/`. Read the relevant ones before you change a part of the code.

## Checks

Run these before you push. CI runs the same three:

```sh
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

CI's `msrv` job also runs `cargo check --locked --workspace --all-targets` on the minimum Rust that `rust-version` in `Cargo.toml` declares, 1.90. Raise both together when a change or a dependency needs a newer Rust.

CI’s `macos` job runs on Blacksmith macOS 26. It tests `ktesio-model` and `ktesio-verify`, builds the CLI and runs the smoke test and [end-to-end fixtures](#end-to-end-fixtures). Linux runs the full workspace suite.

CI's `windows` job compiles and runs core unit tests across all workspace crates (`cargo test --locked --workspace --lib --bins`) on Windows, builds `ktb.exe`, and runs `scripts/smoke.ps1`. Keep Windows-specific process-tree tests named `windows_...` and ensure new unit tests stay portable across Unix and Windows.

`scripts/smoke.sh KTB` (`scripts/smoke.ps1` on Windows) runs the main commands of a built `ktb` in a throwaway repo, with no network, model or host. CI runs it on Linux, macOS and Windows, and the release runs it on every binary before the upload. Keep the two scripts to the same steps; `crates/ktesio-cli/tests/ci_gates.rs` compares them.

The `deny` workflow runs [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) on every pull request and once a day. It fails when `Cargo.lock` holds a crate with a RustSec advisory, a yanked version, a source other than crates.io or a licence `deny.toml` does not allow. Run `cargo update -p <crate>` to take the fixed version. For an advisory that does not reach `ktb` and has no fix yet, add its id to `ignore` in `deny.toml` with the reason.

### Review screenshots

Keep new screenshots on the pull request. Commit only the dated links in the [review manifest](https://github.com/Ktesio/build/blob/main/docs/evidence/README.md). It shows a before-and-after pair and explains how to preserve links when images move.

## Budgets checked in CI

Each limit is a ceiling or a floor, and a breach fails the build. Token counts are estimates: bytes divided by 3.5.

| Budget | Limit | Where |
| --- | --- | --- |
| Cold start | < 20 ms median (`ktb status`, 50 runs) | `scripts/cold-start.py` |
| `ktb status` on 400 records | < 30 ms CPU median (50 runs), < 80 ms on macOS | same |
| Size of the `ktb` binary | < 28 MB on Linux | same |
| Each skill or agent file | < 1,200 tokens | `crates/ktesio-cli/tests/budgets.rs` |
| The agent install guide, `docs/static/install.md` | < 1,200 tokens | same |
| All 9 tool schemas | < 1,500 tokens | same |
| The `AGENTS.md` rules block, in both forms | < 200 tokens | same |
| The MCP instructions, in both forms | < 80 tokens | same |
| Context pack on a 100k-line repo | < 1 s wall, end to end | `scripts/bench-pack.py` |
| Peak memory of the first sync of 5,000 source files | < 40 MB on Linux | `scripts/bench-scale.py` |
| CPU time of the first sync in a new worktree at 5,000 and 50,000 source files | < 0.5x the repo's first sync CPU time at each size on Linux | `scripts/bench-scale.py` |
| Retrieval quality, on the records of one pinned commit | recall hit@1 >= 62% and hit@5 >= 84%, pack hit@5 >= 80% | `scripts/bench-recall.py` |
| Record files one command parses | with a warm cache, zero for unchanged records and one for a sync after one record edit | `crates/ktesio-cli/tests/ops_counts.rs` |
| Work of a sync after one edit, and of a search | exactly its cap: files whose module edges are computed, rows the vector sweep reads, vectors scored | unit tests in `ktesio-index` and `ktesio-context` |
| File system calls per record | with a warm cache, 0 opens and 0 reads for `status`, `recall <id>` and an unchanged sync; 0 stats per record for `recall <id>`, 1 stat per record for `status` and unchanged sync (±0.1 per record) | `scripts/syscalls.py` (Linux) |
| Line coverage of the workspace | >= 90% | the `coverage` job in `.github/workflows/ci.yml` |
| Git processes one command starts | exact counts of 1 for sync, pack and `recall --text`, status 2, `recall <id>` 0, check 2, digest 3, plan 3, verify 6, `verify --commit` 12 | `crates/ktesio-cli/tests/spawns.rs` (Unix) |

`cold-start.py` also times `ktb status` and `ktb recall <id>` in a git repo with 400 generated records (embeddings off) and prints the median CPU time (user plus system) of each. The `status` figure fails the script at 30 ms CPU or more, or 80 ms on macOS, where the same work costs three to five times the CPU; `COLD_START_CPU_LIMIT_MS` overrides that limit, for tests. The `recall <id>` figure is measured only. `COLD_START_RUNS` sets the runs per command (default 50). Hosted CI runners print about 5 to 12 ms for `status`, and a loaded Apple silicon Mac about 20 to 45 ms.

`bench-pack.py` then adds the same 400 generated records (`scripts/bench_records.py`) to its 100k-line repo and prints two more lines, measured only: the median wall and CPU time of a `ktb sync` with nothing to do (`BENCH_PACK_RUNS` runs, default 5), and the wall time until 8 `ktb recall --text` calls started at once have all answered, next to one call alone. `BENCH_PACK_MODEL` sets the bench repo's `[index] model`. Without Python's `resource` module (Windows), both lines print `CPU n/a` and the pack budget still holds.

`bench-recall.py` holds its floors to this repo at the commit `scripts/bench-recall.json` pins, so a record you add cannot fail them, and prints HEAD's figures beside them. For retrieval changes, CI also [compares both binaries on HEAD](@/docs/search.md#diagnosing-changes-in-live-recall) and fails a net loss of first or top-five record hits. [The retrieval benchmark](@/docs/search.md#the-retrieval-benchmark) says when to move the pin.

`bench-scale.py` shows how CPU time and memory grow with the repo (Unix). It runs the main commands on generated repos of 400 and 2,000 records, and of 500 and 5,000 source files with a fresh `git worktree` of each, and prints the median CPU and the peak memory at each size, then each ratio: a command's CPU over its CPU at the smallest size, and a new worktree's first sync over the repo's own. `--tier full` goes up to 10,000 records and 50,000 files. The `scale` workflow runs that weekly on `main` with the model off and on, and for a branch with `gh workflow run scale.yml --ref <branch>`: take Linux figures from its log, since the same work costs several times the CPU on macOS.

On Linux the first sync of 5,000 files must peak below 40 MB (`PEAK_LIMITS_MB`, `dec-5zr3bq`). At 5,000 and 50,000 files, a new worktree's first sync must use less than half the CPU time of the repo's first sync in the same run (`LIMITS`, `dec-tbrb4j`, `dec-xsqfbk`). Other ratios are measured only. Tests can set `BENCH_SCALE_RATIO_LIMIT` to override the limit for every ratio.

Each of these scripts, and `syscalls.py`, also prints its figures as `BENCH` lines of JSON (`name`, `value`, `unit`) and appends them to the file `BENCH_OUT` names. CI shows that file in the job summary and keeps it for 90 days as the artifact `bench`. The weekly `scale` workflow reads it back for `main` and fails when a figure rose: the median of the last 7 green runs is at least 2 times that of a baseline for a time, or 1.25 times for a size in MB (`dec-5zr3bq`). The baseline is the last green run of each day, from 7 to 60 days before the newest run, so a rise shows however many merges followed it. The job stays red until the rise is undone or about half the baseline has it, some five weeks. The job's two steps in `.github/workflows/scale.yml` give the same table locally.

`faults.rs` (Unix) runs commands under a `git` that fails, is missing or is slow, from one table of command, repo state, fault and what must hold: add a row for a new case. Git reads go through `ktesio_model::git`, which returns git's words and the fix; write `.ok()` where a command can do without the answer.

`spawns.rs` puts a `git` shim first on `PATH` that logs each call, runs each command once in a small repo and fails when one starts more git processes than its cap, listing the calls. It also fails when a command starts fewer than its cap, so a change that cuts a count must lower the cap in the same PR.

The counts of work are held the same way, so a change that does less must lower the cap in the same PR (`dec-n9t51z`). `syscalls.py` runs each command under `strace` on 400 and 4,000 records and compares the calls each record adds. To run it away from Linux, give a container a Linux build of `ktb` with `git`, `python3` and `strace`.

The reply limit is a setting, and no CI job checks it: `recall` cuts its reply to `[budgets] reply` tokens, 2,000 by default.

The workspace release profile optimizes bundled SQLite for size. When changing it, compare startup, indexing, pack and recall on the same fixtures and check the Linux binary size in CI.

### Kill test

`python3 scripts/chaos.py target/release/ktb` (Unix) runs `sync --full`, `record` and `plan` in a generated repo of 400 records, 120 times in all, and kills each with `kill -9` at a random moment. After every kill `ktb status` and `ktb sync` have to exit 0, every record has to load and the index has to pass SQLite's integrity check; at the end no temp file may be left under `.ktesio/`. A failure prints the command, the delay and the seed: `--seed` repeats the delays, `--runs` sets the count. It takes about 15 seconds, up to a minute on a loaded machine. CI does not run it, since it depends on chance; `crates/ktesio-cli/tests/chaos.rs` runs six rounds of it and checks that it sees damage. Run it when you change how records, plans or the index are written, and before a release.

### Measure coverage locally

Coverage counts the `ktb` binaries the CLI tests spawn as well as the tests themselves. Install [cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov), then run it:

```sh
rustup component add llvm-tools-preview
cargo install cargo-llvm-cov
cargo llvm-cov --workspace --summary-only
```

Add `--show-missing-lines` to list the lines no test reaches. A test helper that clears the environment for `ktb` must pass `LLVM_PROFILE_FILE` through, or that `ktb`'s lines go uncounted.

A test that kills a `ktb` can leave its `.profraw` file half written, and the merge then fails with "no profile can be merged". Set `LLVM_PROFDATA_FLAGS=--failure-mode=all`, as CI does, to name such files and report from the rest.

A test that makes a folder under the temp dir, in `tests/` or in a unit test module, removes it in a `Drop`, so it goes when an assertion fails too; a `let _ = remove_dir_all(&dir)` at the end of a test is skipped when one fails. A helper that runs `ktb` on a terminal through `script` sets `KTESIO_NO_UPDATE_CHECK=1`, and a test that starts the update check on purpose waits for its write, or the detached check writes into the folder after it is gone. `crates/ktesio-cli/tests/temp_cleanup.rs` checks the first two rules.

A test that writes a program and then runs it, such as a stand-in host, a git hook or a copy of `ktb`, writes it with `write_exe` or `copy_exe` from `crates/ktesio-cli/tests/support/exe.rs`. They write from a child process; a file the test process wrote itself sometimes cannot run on Linux while another test starts a process ("Text file busy"). `crates/ktesio-cli/tests/exec_writes.rs` fails on a mode such as `0o755`, `chmod` or `fs::copy` in a test; for a folder or a file that never runs, say so in a `// Not run: ...` line above the call.

## End-to-end fixtures

`scripts/bench-e2e.py KTESIO --host claude|codex` runs the three fixtures in `bench/`, each in a fresh git repo:

- a greenfield CLI;
- a feature in an existing repo, tagged `money`, that reuses a recorded decision;
- a refactor.

Each fixture gets `ktb init`, a plan of tasks and calls with no tiers, `ktb run`, and then the hidden acceptance tests. The script reports pass or fail, the tiers each task used, attempts, tokens, cost and time.

`--host solution` replays reference solutions instead of a model. CI runs it at zero tokens, along with forced-retry and forced-escalation variants.

`scripts/bench-compare.py` compares Ktesio Build with SpecKit, BMAD and plain Claude Code. See [Benchmarks](@/docs/benchmarks/_index.md).

### Comparing the cost of successful tasks

Run `python3 scripts/bench-context.py --report /path/to/trials.jsonl` to read one trial ledger. This command launches no host and writes nothing. Check the JSON fields `valid`, `eligible` and `reason`. A successful command only means the report was produced. It never authorizes spending or changes a default.

The report requires one complete rotation of six fixtures, three repetitions and three conditions (plain, current, candidate). It checks order, suite fingerprint, model, charged usage, retry counts and the $30 ceiling. A pending attempt, a duplicate or a missing charge blocks comparison. A solution run checks the fixtures offline. Its zero-dollar rows cannot establish savings.

For each condition, cost per success divides the cost of **all** attempts by successful tasks. It is absent (`null`) with no successes. Host charges already include internal retries. The candidate must shrink at least three fixture packs and preserve every current success on the same fixture and repetition. Unsafe changes, unrelated edits and lost work disqualify the comparison.

`eligible` means the result merits review. Require a lower cost per success or fewer median human interventions on the chained task. The host's permission denials are a separate count. To evaluate the intervention criterion, supply independently observed `human_interventions` on every row of a separate analysis copy. Keep the original ledger unchanged.

Verify the ledger's origin, binaries and actual charges separately. The report checks internal consistency. It cannot authenticate a ledger or turn simulated trials into evidence about a paid host. Check [required pack evidence](@/docs/search.md#comparing-planned-packs-under-pressure) before considering any change.

### Replay a stalled task offline

Run `python3 scripts/bench-workflow.py target/release/ktb --baseline /path/to/ktb-0.0.42 --runs 3` on macOS or Linux. Omit the baseline for a candidate smoke test. The script creates disposable repositories, feeds synthetic evidence, checks expired approval handling on the candidate and exercises citation failure, a stopped check, timeout and authorized repair. Compare median time and the individual samples. A zero baseline for repeated work gives no percentage saving. This replay cannot establish production spending or human effort.

### Replay linked worktrees

On macOS or Linux with Git and Python 3.9 or later, run

```sh
python3 scripts/bench-outcomes.py target/release/ktb --baseline /path/to/ktb-0.0.43 --runs 3
```

Omit `--baseline` to check just the candidate. A single candidate run also runs in the Unix test suite. Each sample starts with a disposable repository and five new linked checkouts. It uses public commands, real Git merges, a short wall-clock pause and a local exchange. It never writes a progress ledger or adjusts a clock. A disposable operator grants verification and cleanup. No model, network or deployment is needed.

Check `misses`, `on_resume`, `unreviewed_launches_after_misses`, `prerequisites` and `after_merges`. The candidate must stop before an unreviewed third launch. One reviewed diagnostic can run once. A proven reply resets the counts. Two supporting merges bring the hold back, and the operator can still release the reservation. The baseline uses the same checks without the new outcome commands. Compare the decisions and launch log first. Elapsed time includes setup and the pause. It does not measure production savings or a full 90-minute wait.

## Releases

The workspace `version` in `Cargo.toml` drives `.github/workflows/release.yml`:

| Version | Publishes |
| --- | --- |
| `0.2.0` | a release, marked latest |
| `0.2.0-rc.1`, `0.2.0-beta.1` | a pre-release |

A release runs when `main` gets a version that has no `v` tag yet. To cut one:

1. Set `version` under `[workspace.package]` in `Cargo.toml` and on each `ktesio-*` entry under `[workspace.dependencies]` (crates.io needs it), and under `[extra]` in `docs/config.toml` (the site header shows it). `crates/ktesio-cli/tests/release.rs` checks they match. Then run `cargo check` to update `Cargo.lock`. Add a `## [0.2.0] - YYYY-MM-DD` section to `CHANGELOG.md` with the user-facing changes since the last release, and a link line for it at the bottom.
2. Merge that in a `chore: release v0.2.0` pull request. Merging is the release: the push to `main` finds no `v0.2.0` tag, builds, and creates the tag `v0.2.0` with the GitHub release on the merge commit. Nothing runs locally. The release waits for a green `ci` run on that commit before it publishes (`dec-9ffe82`).

When `v0.2.0` already exists, the run on `main` stops after one short job. A run that fails partway is retried with **Re-run failed jobs**: when its `gate` job stopped because a flake made `ci` red, re-run `ci` first. When `main` needed a fix, a re-run stays on the old commit: merge the fix, then use **Run workflow**. Crates already at the version are skipped. **Run workflow** on `main` releases the version on `main` if it has no tag yet. Pushing a tag by hand (`git tag -s v0.2.0 -m v0.2.0 && git push origin v0.2.0`) also works. The tag must equal the workspace version with a `v` in front, and the workflow checks that before it builds.

The workflow builds `ktb` for x86_64 and arm64 Linux, arm64 and x86_64 macOS, and x86_64 Windows from a clean tree without a build cache. Each binary passes the smoke script before upload. Both Mac builds use Blacksmith macOS 26 on Apple Silicon. The Intel binary runs under Rosetta for the smoke test and on an Intel Mac for the installation check after release. The release workflow uploads one archive per target (`ktb`, `LICENSE`, `README.md`), `SHA256SUMS`, and the attestation bundle `provenance.jsonl` (from `actions/attest-build-provenance`'s `bundle-path` output), attests the build provenance of every archive and `SHA256SUMS` ([Verify a download](@/docs/getting-started.md#verify-a-download)), and uses the version's `CHANGELOG.md` section as the release notes (`scripts/release-notes.sh` prints it; the workflow stops before building when it is missing). Then two jobs run:

- **crates** publishes every workspace crate to crates.io in dependency order, with [trusted publishing](https://crates.io/docs/trusted-publishing): the job trades its GitHub OIDC identity for a short-lived token, so no token is stored. Crates already at the version are skipped, so a re-run after a partial publish uploads only the rest. `cargo install ktesio-build` installs `ktb`. Pre-releases publish too; `cargo install` skips them unless asked for the exact version.
- **homebrew** writes `Formula/ktb.rb` (macOS and Linux, arm64 and x86_64) from the checksums and pushes it to [Ktesio/homebrew-tap](https://github.com/Ktesio/homebrew-tap) with a GitHub App token, so `brew install ktesio/tap/ktb` works. It skips pre-releases, and it skips the push while this repository is private, because brew downloads the archives anonymously.

When the release run ends, the `release-check` workflow installs the new version on clean runners through `install.sh` and `install.ps1`, Homebrew, cargo and mise, updates to it with `ktb update` from the release before (mise pins a version, so only the install), and runs the smoke script from the release's own tag on the result (`dec-xyz7jk`). For binary upgrades, the job passes its read-only GitHub token to the installer step so `gh` can fetch attestations for older releases without a bundle. No personal token is needed. A failure names the channel and the version that was left in an annotation on the run: fix it in a new version, or [withdraw it](#withdraw-a-release). **Run workflow** checks the latest release again. `scripts/check-release.sh CHANNEL VERSION [PREVIOUS]` runs one channel by hand, in a container or with `HOME` set to an empty folder.

The install scripts, `docs/static/install.sh` and `install.ps1`, download `ktb-<tag>-<target>.tar.gz` (`.zip` on Windows) and `SHA256SUMS` from the release, so renaming a release asset breaks them. `scripts/test-install.sh` and `scripts/test-install.ps1` test them against a fake release; `.github/workflows/install.yml` runs both when any of these files change.

A pull request that changes the workflow runs every job without publishing: it builds every target, packages and builds each crate as crates.io would, and prints the formula.

crates.io versions can't be replaced or deleted, only yanked. Check the version before you merge the release pull request.

`ktb update` takes the latest version from the crates.io index and the binary from the GitHub release, so keep crates publishing after the release, and keep the archive names (`ktb-vX.Y.Z-<target>.tar.gz`, `.zip` on Windows, holding a `ktb-vX.Y.Z-<target>/` folder) and the `SHA256SUMS` format as they are.

### Check release provenance offline

Run [`python3 scripts/test-provenance.py`](https://github.com/Ktesio/build/blob/main/scripts/test-provenance.py) with GitHub CLI (`gh`) on your path. It verifies the public v0.0.36 `SHA256SUMS` and matches all five archive names and digests against the signed statement. The fixtures omit the archives, so this test does not hash their contents.

Both modes use [`gh attestation verify`](https://cli.github.com/manual/gh_attestation_verify) with the same policy. For this release the arguments are:

```sh
gh attestation verify SHA256SUMS --repo Ktesio/build \
  --signer-workflow Ktesio/build/.github/workflows/release.yml \
  --source-ref refs/heads/main \
  --source-digest 49bf4b7ed9e521c7b7882c59247231861341a2f4
```

- **Signed in, online.** The command above uses GitHub API access to find attestations and may fetch trust material. On 19 December 2026 a signed-in verification on macOS took 5.13 seconds. Its JSON result was identical to the offline result for this release.
- **Signed out, offline.** From `scripts/fixtures/provenance`, append `--bundle bundle.jsonl --custom-trusted-root trusted_root.jsonl`. [Prepare both files in advance](https://docs.github.com/en/actions/how-tos/secure-your-work/use-artifact-attestations/verify-attestations-offline). Verification passed with empty home and config directories, no inherited credentials and blocked HTTP and HTTPS proxies. Changing the checksums, signature, repository, workflow, ref or commit failed, as did missing or malformed proof or roots.

One macOS run measured 39,313,746 bytes for the resolved Homebrew `gh` 2.106.0 executable in either mode. The script reports local sizes in bytes. The manifest took 537, the bundle 10,910 and the root file 39,439. `scripts/test-provenance.py` remains the `gh` conformance cross-check.

**Built-in verifier in `ktb update`.** Binary updates verify Sigstore v0.3 provenance in-process (`crates/ktesio-cli/src/provenance.rs`) using pure-Rust crypto crates (`p256`, `p384`, `ed25519-compact`, `x509-cert`; no `gh` CLI or login required; release binary measured 24.51 MB on macOS, cold start 7.20 ms median). The curated Sigstore Public Good trusted root is embedded at `crates/ktesio-cli/src/sigstore_trusted_root.json` (5,747 bytes, Fulcio root and intermediate valid through 2031, Rekor v1 P-256 and Rekor v2 Ed25519 keys included). Before unpacking or executing a downloaded binary, `ktb update` downloads `provenance.jsonl` beside `SHA256SUMS` (falling back to GitHub's public Attestations API for earlier releases without the sidecar), checks that `SHA256SUMS` has exactly one entry matching the downloaded archive's SHA-256, verifies the Rekor Merkle inclusion proof, checkpoint signature and SET, verifies the Fulcio certificate chain at Rekor's `integratedTime`, verifies the DSSE signature and in-toto/SLSA statement for `Ktesio/build`, `.github/workflows/release.yml`, and `refs/heads/main` or `refs/tags/v<version>`, and requires both the archive and `SHA256SUMS` digests to match.

**Root rotation and recovery.** `ktb update --refresh-roots` (and automatic refresh when cached/embedded roots expire or fail root trust verification) runs a pure-Rust Sigstore TUF client (`crates/ktesio-cli/src/tuf.rs`, bootstrapping from `crates/ktesio-cli/src/sigstore_tuf_root.json`) that walks `N+1.root.json` rotations, checks threshold signatures, rollback versions, expiry, and `trusted_root.json` SHA-256 before atomically updating `<cache>/tuf/trusted_root.json`. When Sigstore rotates keys, also review and update the embedded `crates/ktesio-cli/src/sigstore_trusted_root.json`, `crates/ktesio-cli/src/sigstore_tuf_root.json`, and `scripts/fixtures/provenance/trusted_root.jsonl` in a pull request. Air-gapped installs can still pass `KTESIO_PROVENANCE_ROOT`. `ktb update` never falls back to checksums alone; on any missing, invalid or inconsistent proof it installs nothing and leaves the current binary and repository intact.

### Withdraw a release

A fix in a new version is the first choice. When a release must not be used until then:

1. Yank it: `cargo yank ktesio-build@X.Y.Z`. `ktb update` then stops offering it, and from that version it goes back to the newest one that was not yanked, for release binaries and cargo installs.
2. Make the release before it the latest one, which the install scripts take: `gh release edit vW.X.Y --latest`.
3. Revert the `Formula/ktb.rb` commit in [Ktesio/homebrew-tap](https://github.com/Ktesio/homebrew-tap). `ktb update` prints the Homebrew steps back, and they need that formula.
4. Say in the release's notes what a repo needs whose skills and agents that version installed (`.ktesio/installed` names it): after going back, delete that file, run `ktb init` and commit. `ktb update` says so too, and `ktb update --init` does it.

Keep the GitHub release and its files: a repo may pin that version with mise.

### One-time setup

- **Branch protection.** The ruleset for `main` has to require these checks: `check`, `msrv`, `coverage`, `macos`, `windows`, `deny`, `pr-title`. A required check that does not start, because its job was renamed or got a path filter, blocks every merge; `crates/ktesio-cli/tests/ci_gates.rs` compares this list with the workflows.
- **crates.io.** Trusted publishing works only for crates that already exist, so publish the first version by hand from the tagged commit with a crates.io API token: `cargo publish --workspace --locked`. crates.io lets a new account publish only a few new crate names at once, then about one every ten minutes, so this first run may stop with a 429 partway: wait and publish the rest with `-p` (or ask help@crates.io to raise the limit first). Then, for each of the ten crates, add a trusted publisher in its crates.io settings: owner `Ktesio`, repository `build`, workflow `release.yml`. Revoke the token afterwards.
- **Homebrew.** Create a GitHub App owned by the Ktesio org with one repository permission, Contents: read and write, and install it on `Ktesio/homebrew-tap` only. In this repository, save its client ID as the Actions variable `TAP_APP_CLIENT_ID` and a private key it generates as the secret `TAP_APP_PRIVATE_KEY`. Each run gets a token that lasts an hour and can write only the tap; nothing to renew.
