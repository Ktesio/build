+++
id = "dec-yt06yv"
kind = "decision"
title = "One table of host folder variables"
created = "2026-11-29"
links = ["implements:int-hryfpk", "depends_on:dec-bbw5qb"]
paths = ["crates/ktesio-hosts/src/detect.rs", "crates/ktesio-cli/src/runner.rs", "crates/ktesio-guard/src/lib.rs"]
+++

`HOMES` in detect.rs pairs each host with its variable and its `$HOME` folder. `Env::from_process` keeps exactly those variables, and `host_home` reads the same table, so a fifth host is one line. `run`, `plan`, rollout usage and doctor's plugin scan call `host_home`; none joins `$HOME` itself.
