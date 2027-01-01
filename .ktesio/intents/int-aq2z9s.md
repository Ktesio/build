+++
id = "int-aq2z9s"
kind = "intent"
title = "Keep one outcome across linked worktrees and supporting intents"
created = "2027-01-01"
paths = ["crates/ktesio-model/src/outcome.rs"]
+++

A developer needs one acceptance condition across short tasks, resumed sessions and pull requests. Give linked checkouts a shared parent and retain its clock until explicitly closed.
Out of scope: sharing writable state across clones or changing execution permissions.
ac1: Focusing an active intent survives a different task and a linked worktree without resetting elapsed time.
ac2: Absent observations are visible, and replacing a live parent silently is refused.
