+++
id = "int-dt2t6z"
kind = "intent"
title = "Pure-Rust .git reader to cut git subprocess spawns on hot paths"
created = "2026-12-23"
paths = ["crates/ktesio-model/src/git.rs", "crates/ktesio-cli/tests/spawns.rs"]
+++

Eliminate redundant git subprocess fork/exec overhead on hot ktb commands by reading .git/HEAD, loose and packed refs, and the git index in pure Rust without adding heavy crate dependencies. For developers on macOS, Windows, and large repos where spawning 2 to 14 git processes per command dominates latency.

Out of scope: replacing git commit, git merge, git stash, or git log history walks; breaking GIT_DIR/GIT_WORK_TREE safety checks or fault diagnostics.

ac1: resolving HEAD, branch name, and common git directory works via pure-Rust .git/ reads for normal repos, linked worktrees, packed-refs, and symbolic refs, falling back cleanly when git metadata is unreadable or non-standard.
ac2: reading tracked file lists and working-tree change detection reads the binary .git/index (v2/v3/v4) in pure Rust where safe, matching git's output for tracked, modified, deleted, and untracked files.
ac3: git subprocess spawn counts drop across hot commands and crates/ktesio-cli/tests/spawns.rs enforces the lower caps while all git fault and worktree tests pass.
