+++
id = "int-280gd7"
kind = "intent"
title = "Goal runs build what they can under one cap"
created = "2026-11-28"
links = ["depends_on:int-35atjd"]
paths = ["crates/ktesio-cli/src/goal.rs", "crates/ktesio-verify/src/run.rs"]
tags = ["run"]
+++

Goal trials stopped at the first blocked part with budget left, and each rerun started the cap over.
ac1: a goal run passes over a part left unfinished and builds the parts that don't depend on it.
ac2: the cap counts every run of a goal until `--reset-spend`.
ac3: a check that needs a clean tree stops the task at once; kb-shape asks for checks that can pass before release.
