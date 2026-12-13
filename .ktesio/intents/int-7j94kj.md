+++
id = "int-7j94kj"
kind = "intent"
title = "Verify commit path under contention and failure"
created = "2026-12-13"
paths = ["crates/ktesio-verify/src"]
tags = ["verify"]
+++

One lane intent for all B items: retry git index writes on a held index.lock, restore only what an attempt staged, a time limit on git commit and revert commits ([verify] commit_timeout_s, default 300 s), post-commit state in one transaction healed from trailers, one git status for changed files (refreshing the index), a raw diff for the cache key, and one grep for all acceptance checks. For anyone running verifies side by side, behind slow commit hooks, or after a crash between the commit and its state. One acceptance check per item.

Out of scope: a lock between concurrent verifies (dec-pa55dg), process groups for checks and hosts (their own items).

ac1: `verify --commit` started while another git holds `.git/index.lock` waits it out and commits once the lock goes; a lock that stays fails after about 3 s with an error naming the lock and a sibling's commit hook, and nothing of the attempt stays staged.
ac2: a commit that fails restores only the paths the attempt staged: a sibling's staged path stays staged and `git diff-files` is empty afterwards.
ac3: a commit or revert commit whose hook outlives `[verify] commit_timeout_s` (default 300 s) is stopped; verify errors naming the setting, the index is as before and the next MCP call is answered.
ac4: run state written after a commit lands in one transaction, and a planned task whose commit landed without its state is marked done from its own non-reverted `Ktesio-Task:` trailer on HEAD, with no attempt added.
ac5: verify lists changed files with one `git status` that refreshes the index, so a fresh clone's racily clean entries cost one refresh, not a content diff per verify.
ac6: the check cache key comes from `git diff --raw` with external diff tools and textconv off: a set `diff.external` is never run.
ac7: verify finds the tests citing every acceptance check of a task with one grep, and `#ac10` alone does not count as citing ac1.
