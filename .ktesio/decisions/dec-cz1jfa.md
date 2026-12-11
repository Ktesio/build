+++
id = "dec-cz1jfa"
kind = "decision"
title = "Superseding a decision lists what was built on the old one"
links = ["depends_on:dec-tpcrq0"]
created = "2026-12-11"
paths = ["crates/ktesio-cli/src"]
tags = ["public-api"]
subject = "supersede-impact"
+++

Superseding a decision lists what was built on the old one, read-only, the way `reject` lists the commits built on an assumption. The reply of `record` (CLI and MCP) for a decision with `supersedes` adds `built_on`: the commits on HEAD since the old decision was created that touch its `paths`, each with sha, subject and its `Ktesio-Task` id when it has one, and the planned tasks whose settled calls cited it. The terminal prints one line per commit. Nothing in the tree changes.

Why: a person replacing a choice can't see what the old one shaped, so they can't judge what the new direction must revisit.

Not chosen: reverting from this list (see dec-tpcrq0); leaving it to `recall` and `git log`, which needs the paths and date by hand.
