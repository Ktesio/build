+++
id = "int-e4tm0h"
kind = "intent"
title = "verify stages only a slice's own changes; a re-plan keeps ids"
created = "2026-11-29"
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-guard/src/lib.rs"]
tags = ["verify"]
+++

ac1: `verify --commit` skips untracked paths older than the slice unless planned, and stops when no plan says whose they are.
ac2: a failed command's output is saved whole; `failure` leads with the failure lines and names the log.
ac3: `[verify] env`, `detach` and `detect` shape the commands' environment and switch auto-found commands off.
ac4: a re-plan keeps each id and leaves finished ones alone; `amend` changes one.
ac5: plan entries take an `id`; `depends` takes positions or ids; the skill shows the format.
