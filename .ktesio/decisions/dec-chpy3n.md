+++
id = "dec-chpy3n"
kind = "decision"
title = "Time status on 400 records, measured only until it gets a limit"
created = "2026-12-12"
links = ["implements:int-qfs6ja"]
paths = ["scripts/cold-start.py", "docs/data/facts.toml"]
tags = ["bench", "perf"]
+++

`scripts/cold-start.py` also times `ktb status` and `ktb recall <id>` in a git repo with 400 generated records, committed and synced with embeddings off, and prints the median CPU time (user plus system) of each. The figure is measured only: the script's exit code still answers the empty-repo 20 ms wall budget alone, and `docs/data/facts.toml` lists the figure under `measured_only`, apart from the ceilings CI enforces, so the site never calls it a limit. A follow-up sets the failing CPU limit from the improved figure once two changes have landed: a sync with nothing to do skips the write lock, the record load and the model load, and the MCP server keeps parsed records between calls on unix; until then a limit would be set on a number about to drop.

Decided by Islam on 2026-12-12: add the 400-record `status` measurement as measure-only, and set the limit after those two changes land.

The records are generated, not copied from this repo: a fixed count and fixed text keep the figure comparable across changes, while this repo's own records grow with every PR. Their mix follows this repo: 40% intents with three acceptance checks, 54% decisions that implement one (every tenth restates the one before), assumptions and lessons, each about a kilobyte. CPU time, not wall, because the figure is meant to stay steady on a loaded machine and on hosted CI runners.

First figure, a release build on an Apple silicon Mac under load: `status` 33 ms CPU, `recall <id>` 23 ms CPU, against about 6 ms for `status` on an empty repo.

Not chosen: a failing limit now, which would pin today's cost or be loose enough to catch nothing; timing a clone of this repo, whose record count and text change in every PR.
