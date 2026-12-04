+++
id = "dec-m4b1kp"
kind = "decision"
title = "Statuses move intents on events ktb sees, edge-triggered and marked moved-by-ktb"
created = "2026-12-04"
links = ["implements:int-qn0s8w"]
supersedes = ["dec-mzfs1w"]
paths = ["crates/ktesio-model/src/moves.rs", "crates/ktesio-model/src/status.rs"]
subject = "status-moves"
+++

A status's `on = { <event> = "<status>" }` moves an intent out of it when a ktb command sees the event: `planned` (plan opens a new slice), `committed`, `checks-cited`, `built` and `deps-done` (verify --commit against HEAD, sync from the commit it last moved for to HEAD, and record --state for deps-done), `slice-closed` (the slice's last task passes, or plan --close) and `task-stopped`. Moves are edge-triggered: a condition already true when the intent entered its status moves nothing, so a person's move back stays; sync reads an intent whose record came in during its window from that commit. One step per event: when several events fire at once, the first one listed in the status's own `on` wins (its table order, not the order of the event list above); moves never chain.

A move is a restatement like `--state`, tagged `moved-by-ktb` with a last `Moved: from -> to on event (ref)` line that progress ignores when it matches bodies, so citations of the old id still count. verify writes and stages it in the task commit, with plan's move for that intent; sync and record --state leave theirs in the tree. A person's `--state` drops the mark. The table is checked on load: known events, defined targets, no move from a done status to one that isn't, no cycle. With no `on`, nothing is read or written.

Why: #203 asks ktb to move stories itself as far as it can see, so a mirror such as Fibery can copy the tag.

Not chosen: level-triggered or computed statuses (a hand move back would be undone, or the tag would stop being the status); GitHub events (ktb doesn't read GitHub); a default `open -> done` move (it would write records into task commits that ktb doesn't write today).

Restates dec-mzfs1w, which said the first event "in that order" (the event list) wins; the code (`moves::due`) has always taken the first fired event in the status's own `on`.
