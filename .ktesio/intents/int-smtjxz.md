+++
id = "int-smtjxz"
kind = "intent"
title = "A ktb-pivot skill walks a person's change of direction"
created = "2026-12-11"
links = ["depends_on:dec-80gaz3", "depends_on:int-7yrqzc", "depends_on:int-xyvbzs"]
paths = ["crates/ktesio-hosts/packages/skills/ktb-pivot"]
tags = ["skills"]
+++

When a person says "do it differently", "drop that", "redo X" or "change of plan" mid-build, the host agent should follow one short recipe instead of piecing it together (dec-80gaz3, dec-8nkqjp).

Out of scope: changing `ktb-build` or `ktb-shape` beyond a one-line pointer.

ac1: `ktb init --host claude,codex` installs a `ktb-pivot` skill for each host from `crates/ktesio-hosts/packages/skills/ktb-pivot/`, and `tests/budgets.rs` holds it under 1,200 tokens.
ac2: its description triggers on a change of direction mid-build (drop, redo, re-plan, back out), and its steps are: read `status` and the slice; supersede the intent and decisions that change, showing `built_on`; re-plan the slice when the intent's checks still hold, else close it; show the slice's commits and revert only those the person names, none by default, with a forward fix for partial changes; then `ktb-build` on the live intent.
ac3: `ktb help`, README and the docs' skills list name `ktb-pivot`.
