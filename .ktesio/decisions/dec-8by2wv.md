+++
id = "dec-8by2wv"
kind = "decision"
title = "OpenCode tiers default to the host's model; a set tier rides provider/model#effort"
created = "2026-12-07"
links = ["implements:int-qgbqyf", "implements:int-hw0xcs"]
paths = ["crates/ktesio-model/src/config.rs", "crates/ktesio-hosts/src/install.rs", "crates/ktesio-hosts/src/exec.rs"]
tags = ["hosts"]
subject = "opencode-tiers"
+++

`[tiers.opencode]` defaults to `default` for fast, balanced and deep: the tier agents carry no `model` line and OpenCode uses the model the user configured. A tier set to `provider/model` gets `model: provider/model#<effort>` in its agent file and `--model provider/model#<effort>` on headless runs, the effort riding on OpenCode's model variant.

Why: Islam chose the host default (2026-12-07). OpenCode resolves models through the user's own providers, and a name they don't have fails; the default never breaks a setup, and the docs show how to set real tiers.

Not chosen: Anthropic defaults mirroring the Claude tiers (fails without that provider); asking at init (an interactive step `init` doesn't have for other hosts).
