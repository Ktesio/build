+++
id = "int-cmj2qq"
kind = "intent"
title = "init asks about tier profiles only on change"
created = "2026-11-29"
paths = ["crates/ktesio-cli/src/init.rs"]
+++

At a terminal, `ktb init` asks about Codex tier profiles only when it would change one.

- ac1: in a new home, init asks about 3 tier profiles and writes them on y.
- ac2: with every profile current, init does not ask.
- ac3: with one profile edited, init asks about "1 tier profile".
