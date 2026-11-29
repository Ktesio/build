+++
id = "dec-bpb7y4"
kind = "decision"
title = "init and import warn on a checkout behind its upstream; a writing import needs --force"
created = "2026-11-29"
links = ["depends_on:dec-hyny2d"]
paths = ["crates/ktesio-cli/src/upstream.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["migrate"]
subject = "import-stale-checkout"
+++

`ktb init` and `ktb import` compare HEAD with its upstream branch as the last fetch left it (`git rev-list --count HEAD..@{upstream}`, no fetch): when behind, the reply has `behind` (commits and upstream) and a warning line. `init` and a dry run go on; a writing import stops with exit 3 until the person pulls or passes `--force`, unless HEAD also has commits of its own (`ahead`, a feature branch tracking `origin/main`), which gets the warning only, since its records would be made from old documents and the next import would supersede them. No upstream, or not behind: nothing. Why: a first migration ran 115 commits behind and imported old planning. Not chosen: a network fetch (slow, needs credentials) and refusing `init` too (it writes no planning records).
