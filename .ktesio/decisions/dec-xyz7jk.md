+++
id = "dec-xyz7jk"
kind = "decision"
title = "After a release, a workflow installs it through every channel and updates to it from the version before"
created = "2026-12-16"
links = ["implements:int-asf52b", "depends_on:dec-nqemtp", "depends_on:dec-rn4tt0", "depends_on:dec-cdpdyh"]
paths = [".github/workflows/release-check.yml", "scripts/check-release.sh", "scripts/check-release.ps1"]
tags = ["ci", "release"]
+++

After a release is published, the `release-check` workflow installs it on clean runners through every channel a user has, and updates to it from the release before:

- `install.sh` with the release binary on x86_64 and arm64 Linux (22.04, the oldest glibc it runs on) and on arm64 and Intel macOS, and `install.ps1` on Windows; both scripts as build.ktesio.dev serves them.
- Homebrew on macOS and Linux, `cargo install ktesio-build` as the README says it, and mise, which checks the attestation.
- Each leg except mise installs the version before through the same channel, runs `ktb update`, removes it, installs the new one, and runs the smoke script (dec-nqemtp) on it: the copy in the release's own tag, since a newer one may expect what that release does not do yet. v0.0.35 and older have none and get the current copy. mise pins versions, so `ktb update` leaves it alone.

The Homebrew legs unset `HOMEBREW_NO_AUTO_UPDATE` and `HOMEBREW_NO_INSTALL_CLEANUP`, which GitHub's runner images set and a user's machine does not: with the first the tap never moves to the new version.

A leg tries for five minutes, since the crates.io index and the tap can lag. An install that gives the new version and still exits with an error fails at once. A failure is a red run with one annotation that names the version, the channel and what was left installed.

Why: nothing looked at a release after it was published. A wrong checksum in the formula, a crate that only builds with our lockfile or an update that breaks the version before reached every user first.

It starts from `workflow_run` on `release`: that workflow creates the release with its own token, and GitHub starts no `release` event for those. The check reads the tag on the commit the run built, so a run on main that released nothing is skipped. It needs no secret and no permission but to read the repository. A pull request that changes the check runs it on the latest release.

Not chosen: opening an issue on failure, which needs a token that writes (as in dec-cr807j); undoing a bad release, which stays a person's decision.
