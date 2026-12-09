+++
id = "dec-frb7kx"
kind = "decision"
title = "fetch each run"
created = "2026-12-09"
supersedes = ["asm-heqkvh"]
paths = [".github/workflows/ci.yml", "AGENTS.md", "docs/content/docs/development.md"]
tags = ["ci", "docs", "naming", "release"]
+++

ci.yml caches cargo only; the model is fetched on each run

CI fetches the model from Hugging Face on each run (about 30 MB) rather than adding a cache action

Assumed: fetch each run
