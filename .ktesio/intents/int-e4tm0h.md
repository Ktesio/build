+++
id = "int-e4tm0h"
kind = "intent"
title = "verify stages only a slice's own changes; a re-plan keeps ids"
created = "2026-11-29"
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-guard/src/lib.rs"]
tags = ["verify"]
+++

Field feedback from a migrated repo: verify swept old drafts into history, cut the failing test out of its output, ran checks unlike the shell did, and a re-plan re-issued every id.
ac1: `verify --commit` leaves out untracked paths that predate the slice and that the plan doesn't name, and stops when no plan can tell whose they are.
ac2: a failed command's whole output is saved under `.ktesio/cache/logs/`, and `failure` leads with the failure lines and names the log.
ac3: `[verify] env`, `detach` and `detect` set the commands' environment and switch the auto-found commands off.
ac4: re-planning a slice keeps each id it still has and leaves finished ones alone; `amend` changes one.
ac5: plan entries take an `id`, and `depends` names earlier ones by position or id; the skill shows the format.
