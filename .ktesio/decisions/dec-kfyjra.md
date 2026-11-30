+++
id = "dec-kfyjra"
kind = "decision"
title = "Site and docs copy: plain, exact, every number from one sourced file"
created = "2026-11-29"
links = ["depends_on:dec-wsnn7d"]
paths = ["docs/**", "README.md"]
tags = ["docs", "copy"]
subject = "docs-voice"
+++

Copy on build.ktesio.dev and in the docs is written engineer to engineer and claims only what the code, a benchmark page or a CI check proves. Why: the owner asked (29 November 2026) for copy that shows an engineer what changes with Ktesio Build; a claim a reader can check is the strongest one the site can make.

Rules:
- Short sentences, second person, present tense. Say what happens and name the command or file behind it.
- No multipliers or superlatives the repo can't prove ("10x", "fastest", "seamless", "powerful").
- Every number says whether it is a CI ceiling or a single measurement, and links to its source. One-sample benchmarks say so.
- Say where Ktesio Build loses next to where it wins: on small one-off repos a plain agent is cheaper.
- One name per thing. The four steps are "plan, guard, run, settle" everywhere.
- Example output is real output from this repo, or it is labelled "example".
- A fact has one home page; other pages link to it.

Numbers the templates show live in `docs/data/facts.toml`, each with a comment naming its source, not typed into templates. The home page message order: the promise (a memory, a budget and a definition of done for the agent you already use), the proof (the second feature cost less than the first), the four steps, the team setup, the tool's own budgets, where it loses.
