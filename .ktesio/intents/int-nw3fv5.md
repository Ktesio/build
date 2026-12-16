+++
id = "int-nw3fv5"
kind = "intent"
title = "verify leaves what a sibling staged in the index"
created = "2026-12-16"
supersedes = ["int-r3v78c"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

Issue #266: verify ran `git commit` with no pathspec, so the index went in whole, sibling paths staged while the checks ran included; and every path staged before it started counted as its own, a sibling's included.

ac1: verify takes only the paths it settled on before its checks, any under its `files`, its status moves and a rename's old name; what else is staged then stays staged and is named in `left_out` with a flag.
ac2: a path staged before verify starts that a sibling running beside it (same group, not done) names stays staged for that sibling, whose own verify then takes it.
ac3: a path staged by hand that no sibling beside it names is still taken; with nothing else staged verify commits the index as it is, and in a stopped cherry-pick or revert it makes no commit.
