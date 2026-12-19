+++
id = "dec-4qccz4"
kind = "decision"
title = "Task packs and headless prompts refuse slices stranded by a rewrite"
created = "2026-12-19"
links = ["implements:int-62p65y", "depends_on:dec-dzf49q", "depends_on:dec-0ccm1c", "depends_on:dec-72ftkq"]
paths = ["crates/ktesio-context/src/lib.rs", "crates/ktesio-cli/src/runner.rs"]
tags = ["pack"]
subject = "stranded-task-context"
+++

A task keeps its planned goal and check numbers. Following a rewrite could pair that goal with a check that now says the opposite or leave the check without text. Before returning a task pack, use the same stranded predicate as status. Refuse a rewrite with both intent ids, the command to close the slice and the intent to plan. Follow status-only moves through status_head.

A current index with the original intent still active needs no record load. If sync kept an old index, check the records before using even a cached pack. The old intent can still look active there. The headless runner packs free text, so it checks the task separately when building its prompt, even for a task with no check citations. Neither path changes the slice or moves the intent.
