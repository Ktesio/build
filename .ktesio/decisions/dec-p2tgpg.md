+++
id = "dec-p2tgpg"
kind = "decision"
title = "git commit hooks and signing get a 300 s limit of their own"
created = "2026-12-13"
links = ["implements:int-7j94kj"]
paths = ["crates/ktesio-verify/src/bounded.rs", "crates/ktesio-verify/src/revert.rs", "crates/ktesio-model/src/config.rs"]
tags = ["verify"]
+++

`[verify] commit_timeout_s`, default 300 s (Islam, 2026-12-12), bounds `git commit` with its hooks and signing, for a task's commit and for the revert commits of `reject --revert` and `plan --close --revert`. It is separate from the checks' `timeout_s`. Past it git gets SIGTERM, on which it removes `index.lock`, then SIGKILL 2 s later: with no terminal on stdin or stderr (MCP) its whole process group, hooks included, which gets SIGKILL even when git died at once; with a terminal git alone, so a passphrase prompt can still read the terminal. Its stdin and output are new private temp files, not pipes, so a hook's leftover child holds nothing. When HEAD moved anyway, a hung post-commit hook, the commit counts as made; HEAD is read from the git dir's files, so no git process is added, and only when they can't tell does `git rev-parse` answer. Why: a hook or signing prompt that never ended blocked the serial MCP server for good. Not chosen: reusing `timeout_s` (900 s, sized for test suites), or no limit. Complements dec-av3m1p and dec-pzx8yv.
