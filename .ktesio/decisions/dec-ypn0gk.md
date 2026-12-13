+++
id = "dec-ypn0gk"
kind = "decision"
title = "Check cache key from a raw diff, no external diff tools"
created = "2026-12-13"
links = ["implements:int-7j94kj", "depends_on:dec-c7hxq1"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify", "perf"]
+++

The key that caches a passing check is HEAD, `git -c core.quotePath=false diff --raw -z --no-renames --no-ext-diff --no-textconv --no-color HEAD`, and an xxh3 of the bytes of each changed file (a link's target text): the given files and every path the raw diff names. Each raw entry keeps its modes, status and path but not its blob ids, since staging a file turns its zeros into an id: staging a change to a tracked file keeps the key, so checks that passed before a `git add` stay cached, while staging a new file still moves it, as before. A changed submodule adds the commit checked out in it, which the raw diff shows as zeros. A changed file that can't be read (no access, or a name that isn't UTF-8) leaves no key: its checks run uncached. It was HEAD plus `git diff HEAD --binary`, a full patch. Why: a porcelain diff runs a repo's `diff.external` on every changed file (3 of 3 in a test) and writes the whole change as text; on a 40 MB change it printed 91 MB in about 2 s, the raw diff 82 bytes in about 0.1 s. The flags match `each_added`. Refines dec-c7hxq1's key encoding; still two git processes. Cost: keys cached before this change miss once.
