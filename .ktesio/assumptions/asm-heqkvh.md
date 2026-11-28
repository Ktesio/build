+++
id = "asm-heqkvh"
kind = "assumption"
title = "fetch each run"
created = "2026-11-28"
paths = [".github/workflows/ci.yml", "AGENTS.md", "docs/content/docs/development.md"]
tags = ["ci", "docs", "naming", "release"]
confidence = 0.7
leash = 50
+++

CI fetches the model from Hugging Face on each run (about 30 MB) rather than adding a cache action

Assumed: fetch each run
