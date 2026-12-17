+++
id = "dec-9ffe82"
kind = "decision"
title = "A release waits for a green ci on its commit, and every main commit gets a full ci run"
created = "2026-12-16"
links = ["implements:int-asf52b", "depends_on:dec-mmdsmh", "depends_on:dec-cr807j"]
paths = [".github/workflows/release.yml", ".github/workflows/ci.yml", "scripts/wait-ci.sh"]
tags = ["ci", "release"]
+++

`release.yml` has a `gate` job that waits for the `ci` run of the push to main on the commit being released, and publishing needs it. Green lets the release go on. Red, cancelled, no run within 5 minutes or no verdict within 45 stops it with the reason and the run's link, before anything is uploaded. After a re-run of `ci` goes green, re-running the gate job finishes the release; the built binaries are kept. That helps after a flake only. When main needs a fix, the fix is another commit, and merging it starts no release unless it touches `Cargo.toml` or `release.yml`: start the workflow on main with "Run workflow". Merging the version bump still is the release, as dec-mmdsmh says; it now takes a few minutes longer at most, since the builds run at the same time.

For that every commit on main needs a verdict. The concurrency group of `ci`, `install` and `docs` is the commit on main and the branch on a pull request, so a push to main no longer ends the run before it, and a new push to a pull request still does. Letting runs queue in one group would not do: GitHub keeps one waiting run per group and cancels the rest.

The checks a pull request needs before it can merge are `check`, `msrv`, `coverage`, `macos`, `windows`, `deny` and `pr-title`. Each must start on every pull request, under the job's own name, or merging waits for ever; `crates/ktesio-cli/tests/ci_gates.rs` checks that. `install`, `docs`, `scale` and `release-check` start only when their files change, so they are not required.

Why: only `check` and `pr-title` were required, 82 of the last 200 `ci` runs on main were cancelled by the next merge, and a release did not look at `ci` at all. A pull request that broke Windows or the minimum Rust could merge, lose its run on main and ship.

Not chosen: starting the release from `workflow_run`, which loses the tag trigger and the path filter; pull requests that must be up to date with main before they merge, which would make every batch of merges wait in line.
