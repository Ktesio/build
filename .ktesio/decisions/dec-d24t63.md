+++
id = "dec-d24t63"
kind = "decision"
title = "Records-only tasks count no tokens; digest rows name their default figures"
created = "2026-11-29"
links = ["implements:int-5tyw19"]
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-verify/src/digest.rs"]
+++

`verify` stores what the host reports in `tokens`. With nothing reported, a passing chore whose change is only under `.ktesio/` gets 0: that is bookkeeping written with `ktb` itself, so no tier ran. A records-only task of another kind, or a failed attempt, may still be an agent's work and keeps the figure. Any other task with nothing reported keeps its tier's default figure (8,000, 25,000 or 60,000), marked as such, and `tokens: 0` says plainly that no tier ran. Not chosen: 0 for every task without a figure, which would hide real work on hosts that report none, or a rule by task kind.

Each `digest` cost row has `estimated_tasks` and `estimated_tokens`, and its line names the part that is a default figure; the one mark on the heading is gone. Rows already in a cache keep their old figures, now named per row.
