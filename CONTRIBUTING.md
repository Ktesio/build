# Contributing

Thanks for helping. Bug reports, fixes, docs and new host support are all welcome.

## Before you start

- Found a bug? Open an issue with the bug form. `ktb doctor` output helps a lot.
- Found a vulnerability? Report it privately, as [SECURITY.md](SECURITY.md) describes.
- Planning something bigger than a small fix, such as a new command, record kind or host? Open a feature request first, so we can agree on the shape before you write it.

## Set up

You need stable Rust. With [mise](https://mise.jdx.dev), `mise install` picks the toolchain from `mise.toml`; otherwise use `rustup`.

```sh
git clone https://github.com/Ktesio/build && cd build
cargo build
cargo install --path crates/ktesio-cli   # optional: puts your build on PATH
```

[Development](docs/content/docs/development.md) explains the crate layout, the fixtures and the performance budgets. Coding agents also read [AGENTS.md](AGENTS.md); Claude Code loads it through `CLAUDE.md`.

## Checks

CI runs these on every pull request. Run them before you push:

```sh
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

CI also builds a release binary and holds it to the budgets: cold start under 20 ms and `status` on 400 records under 30 ms CPU (80 ms on macOS; the same script prints, with no limit, the CPU time of `recall <id>` on those records), a binary under 28 MB on Linux, a context pack on a 100k-line repo under 1 s (that script also prints, with no limit yet, a sync with nothing to do and 8 `recall --text` calls at once), peak memory under 40 MB for a first sync of 5,000 files on Linux, first sync in a new worktree under half the original sync’s CPU time on Linux (5,000 files on pull requests and 50,000 in the weekly run), retrieval quality on this repo's own questions and the records of one pinned commit (it also prints, with no limit, the figures on your branch's records), and the end-to-end fixtures with a stand-in host. To run them locally:

```sh
cargo build --release --locked
python3 scripts/cold-start.py target/release/ktb
python3 scripts/bench-pack.py target/release/ktb
python3 scripts/bench-scale.py target/release/ktb
python3 scripts/bench-recall.py target/release/ktb
python3 scripts/bench-e2e.py target/release/ktb --host solution
```

If you change how records, plans or the index are written, also run `python3 scripts/chaos.py target/release/ktb`, which kills `ktb` 120 times while it writes and checks that nothing broke. CI does not run it. It takes about 15 seconds.

A separate CI job holds line coverage of the workspace at 90% or more. [Development](docs/content/docs/development.md) says how to measure it locally.

A change that makes Ktesio Build slower or its replies bigger needs a reason in the pull request.

## Design records

Ktesio Build records its own design decisions in `.ktesio/decisions/`. Read the ones that touch the code you change. If your change makes a new choice, such as a format, a default or a trade-off, record it in the same pull request:

```sh
ktb record decision --title "Short statement of the choice" --path crates/ktesio-index/src/sync.rs < why.md
```

Don't edit a decision other code relies on. Record a new one with `--supersedes dec-xxxxxx`.

## Pull requests

- Keep one change per pull request, with tests for new behavior.
- Write the title in [Conventional Commits](https://www.conventionalcommits.org) form: `feat: ...`, `fix(verify): ...`, `docs: ...`. CI checks it. Pull requests are squash-merged, so the title becomes the commit on `main`, which the next `CHANGELOG.md` section is written from. Add `!` for a breaking change: `feat(records)!: ...`.
- Update the README and `docs/` when a command, flag, tool reply or file format changes. They are written for developers and for agents, so keep them short and exact.
- A maintainer reviews every pull request. Once CI is green and the review is done, it is squash-merged and the branch is deleted.

### Review screenshots

Attach screenshots to the pull request and keep them out of Git. Add a dated entry to the [review manifest](docs/evidence/README.md) with links to the review and each image. Open the links as a reader before requesting review.

## AI assistance

You are welcome to use AI tools to write code, tests and docs. Ktesio Build is built with them. We ask for two things.

**Disclose it.** Fill in the AI assistance section of the pull request template; CI checks that one box is ticked. When an AI tool wrote a commit, or a large part of it, add a trailer that names the tool and model:

```
Assisted-by: Claude Code (claude-opus-5-5)
```

A `Co-Authored-By:` trailer from your tool is accepted too.

**Own it.** Whoever opens the pull request is responsible for it, however it was written. Before you open one:

- read every line, run it, and test it; you should be able to explain any part of it in review;
- make sure you have the right to contribute it under Apache-2.0, including anything the tool reproduced from elsewhere;
- keep it to the size you would write by hand, and to one change.

Pull requests that look generated and unreviewed, such as bulk changes nobody ran, invented APIs or replies pasted from a chat, are closed without a detailed review. The same goes for issues and security reports that an AI tool produced and the reporter didn't check.

### Squash merges

The default squash uses the pull request description as the commit body. If you have no Ktesio Build task, stop at the checklist. No task ID is required.

If you worked on a task, you can keep its evidence on `main`. This command shows the trailers from commits on your branch.

```sh
git log --format='%(trailers:only)' origin/main..HEAD
```

Keep the AI assistance section and checklist. Leave one blank line after the checklist, then paste the relevant `Key: value` lines as a single final paragraph. Use plain text with no bullets, code fences or blank lines between trailers.

Copy `Ktesio-Task:`, `Ktesio-Intent:` and the other trailers exactly as printed, including any `Assisted-by:` or `Co-Authored-By:` lines. Keep `Ktesio-Checks:` only when a docs or chore commit already carries it.

## Signed commits

`main` accepts only signed commits. Squash merges are signed by GitHub, so your branch can still be merged if its commits aren't signed, but we ask you to sign them anyway. GitHub explains how with [SSH or GPG keys](https://docs.github.com/en/authentication/managing-commit-signature-verification/signing-commits). For SSH:

```sh
git config --global gpg.format ssh
git config --global user.signingkey ~/.ssh/id_ed25519.pub
git config --global commit.gpgsign true
```

Then add the same key to GitHub as a **signing** key.

## License

Ktesio Build is licensed under [Apache-2.0](LICENSE). By contributing, you agree that your contribution is licensed the same way, as section 5 of the license states.

## Code of conduct

Everyone taking part follows the [code of conduct](CODE_OF_CONDUCT.md).
