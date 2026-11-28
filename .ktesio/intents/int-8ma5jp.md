+++
id = "int-8ma5jp"
kind = "intent"
title = "kb-shape shapes a broad goal from what's left"
created = "2026-11-28"
links = ["depends_on:int-f3jana"]
paths = ["crates/ktesio-hosts/packages/skills"]
tags = ["skills"]
+++

"Prepare for release" or "close the gaps" is many outcomes. kb-shape starts from `status --left` instead of reading the repo, writes one intent per gap and a goal intent that depends on them in build order, so status and goal runs can track it.
Out of scope: new tools; the skill stays under its token budget.
ac1: kb-shape, for a broad goal, reads `status` with `left` and `check` with scope all before choosing intents, and writes a goal intent whose depends_on links list the new intents in build order.
ac2: kb-help shows `status` `next` instead of its own decision list.
