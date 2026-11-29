+++
id = "int-m5qfma"
kind = "intent"
title = "The docs are grouped by purpose, split by topic and searchable"
created = "2026-11-29"
links = ["implements:dec-wsnn7d", "implements:dec-kfyjra"]
paths = ["docs/content/docs/**", "docs/templates/**", "README.md"]
tags = ["docs"]
+++

A reader finds what they need from the sidebar or search, and each topic has one page. For engineers and agents using the docs, who today face one 5,000-word page that buries goal runs, spend caps, review, settling and import.

Out of scope: changing any command, flag or file format; Rust code; `docs/static/install.md`.

ac1: the sidebar shows the groups Start, Concepts, Guides, Reference and Internals in that order, and previous/next follows the sidebar; `sh docs/check.sh` fails on a docs page without `weight` or `extra.group`.
ac2: `how-it-works.md` is under 1,500 words and keeps the headings Plan, Guard: the cost of being wrong, Verify, Run headless, Run a goal, At the cap, Settle and check, What's left and what's next, and Import from BMAD or SpecKit.
ac3: the pages routing, planning, verification, run, status, budgets, teams, migrate, hosts and cli exist under `docs/content/docs/`; `learning.md` is gone, and `/docs/learning/` redirects to `/docs/routing/` both in `docs/static/_redirects` and as a built alias page.
ac4: `cargo test --locked -p ktesio-build --test update --test records_doc --test release --test budgets` passes, and `docs/static/install.md` is byte-identical to main.
ac5: the build emits `search_index.en.json`; the search control opens a dialog (also on Cmd/Ctrl+K) that lists matching pages, and stays hidden with JavaScript off.
ac6: no page under `docs/content/docs/` uses a Zola shortcode (`sh docs/check.sh`).
ac7: `search.md` gives the recall floor as hit@1 at 62%; README, the home page and How it works all name the steps "plan, guard, run, settle"; the README docs table lists every docs page.
ac8: the CLI and Configuration pages describe each command and key in prose or table rows, so search finds them.
