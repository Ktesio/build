+++
id = "int-8ma5jp"
kind = "intent"
title = "kb-shape turns what's left into a goal"
created = "2026-11-28"
links = ["depends_on:int-f3jana"]
paths = ["crates/ktesio-hosts/packages/skills"]
tags = ["skills"]
+++

For "prepare the release" or "close the gaps": kb-shape starts from `status --left`, then writes one intent per gap and a goal over them in build order.
ac1: for a broad goal, kb-shape reads `status` with `left` and `check` (scope all) before choosing intents, and writes a goal whose depends_on links list them in build order.
ac2: kb-help shows `status` `next` instead of its own list.
