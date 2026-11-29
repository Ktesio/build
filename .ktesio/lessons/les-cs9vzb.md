+++
id = "les-cs9vzb"
kind = "lesson"
title = "CLI test repos must not read this machine: turn the model off and set KTESIO_APPS_DIR"
created = "2026-11-29"
paths = ["crates/ktesio-cli/tests"]
tags = ["test"]
+++

A CLI test that keeps the real PATH or skips KTESIO_APPS_DIR passes in CI and fails on a developer's Mac.

What went wrong: tests/goal.rs kept the real PATH for its stand-in host, so each repo's first `ktb plan` synced and fetched the embedding model with curl (2.8 s alone, 5 to 15 s with 18 tests in parallel), and `killed_session_ends_its_agents` lost its 4 s session limit. tests/stamp.rs did not set KTESIO_APPS_DIR, so `ktb init` with no --host found /Applications/ZCode.app and reported a third host. Both failed `verify` for tasks that never touched those files.

Do instead: a test repo that can sync sets `[index] model = "off"` in its ktesio.toml unless the test is about embeddings, and every helper that spawns `ktb` sets HOME and KTESIO_APPS_DIR to folders inside the test's temp dir. When verify fails on a test outside the task's files, run that test on main before retrying or escalating: a retry cannot pass.

Example: `Repo::new` in tests/goal.rs appends `[index]\nmodel = "off"`; `goal_repos_never_fetch_the_model` pins it. tests/slice.rs and tests/progress.rs still keep the real PATH with the model on.
