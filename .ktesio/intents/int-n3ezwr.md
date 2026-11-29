+++
id = "int-n3ezwr"
kind = "intent"
title = "init and import say when the checkout is behind its upstream"
created = "2026-11-29"
paths = ["crates/ktesio-cli/src/upstream.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["migrate"]
+++

A first migration ran in a checkout more than a hundred commits behind its upstream and imported old planning documents; neither `ktb init` nor `ktb import` said so.
ac1: `init` and a dry-run `import` name how far HEAD is behind its upstream (`behind`: commits and upstream) from what the last fetch left, with no network call, and go on.
ac2: a writing `import` in such a checkout stops before it writes anything and says to pull or pass `--force`.
ac3: `--force` imports the checkout as it is, and the reply still names `behind`.
ac4: a checkout that is not behind, or has no upstream, gets no `behind`.
