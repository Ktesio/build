+++
id = "dec-3az70r"
kind = "decision"
title = "The member id and the counts shared under it outlive the cache"
created = "2026-12-16"
links = ["implements:int-t3qgk5"]
paths = ["crates/ktesio-guard/src/team.rs"]
tags = ["storage", "routing"]
+++

The member id that names a checkout's `.ktesio/learned/<member>.toml` was only in the cache, so `git clean -fdx` gave the checkout a new one and its own file read as a teammate's. It is now also in the git dir, as `ktesio-member`. A new cache takes it from there. The run state's id wins when both exist, and the git dir's copy follows it: its outcomes were shared under that id, so any other would count them twice.

- The counts in that member's file come from outcomes that went with the cache. The new cache keeps them in `meta` (`member_before`), routing reads them like a teammate's, and `share` adds new outcomes to them. Keeping the id alone would have been worse than losing it: the next `share` would write the file again with almost nothing in it.
- It costs no git call: the git dir is read from `.git`. A git dir that can't be written costs only the second copy.

Not chosen: `ktesio.member` in `.git/config`, as planned. Linked worktrees share that file, but each has its own run state, so every worktree would write one member's file with its own counts: two branches with `[team] share = true` would conflict on it at each merge, and the one merged last would drop the other's counts. The git dir of a linked worktree is its own, and goes when the worktree is removed. Copying slices and spend there too was put off.
