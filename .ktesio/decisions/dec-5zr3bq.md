+++
id = "dec-5zr3bq"
kind = "decision"
title = "Benchmark figures are kept as artifacts of each main run, and binary size has a limit"
created = "2026-12-16"
links = ["implements:int-asf52b", "depends_on:dec-tbrb4j", "depends_on:dec-ghxnrr"]
paths = ["scripts/bench-trend.py", "scripts/bench_lines.py", "scripts/cold-start.py", ".github/workflows/ci.yml", ".github/workflows/scale.yml"]
tags = ["bench", "perf", "ci"]
+++

Each script that measures `ktb` itself (cold start, pack, recall, scale, system calls) prints its figures as `BENCH` JSON lines and appends them to the file `BENCH_OUT` names. CI's `check` job shows that file in the job summary and keeps it as the artifact `bench` for 90 days. The weekly `scale` workflow downloads it for green `ci` runs on main, and `scripts/bench-trend.py` fails that run when the median of the last 7 runs is at least 2 times the median of a baseline for a time, or 1.25 times for a size in MB. The baseline is the last run of each day, from 7 to 60 days before the newest run. With under 7 such days it only shows the table.

Why artifacts: they need no new service, no commit by a bot, no branch to push to and no token that writes. 90 days is the longest a public repo keeps them.

Why a baseline in days and not the last N runs: main got 85 to 110 commits a week in early December 2026, up to 47 in a day, and its last 30 green runs spanned 36 hours. A rise from the middle of the week is in all 30 by Monday, and reads 1.0 times. A baseline older than the last look holds none of it. One run a day keeps the downloads at 60 at most, and a busy day weighs no more than a quiet one. A rise that is meant keeps the job red for about five weeks, until half the baseline has it.

Why 2 times: hosted runners come in kinds, and the same code's `status` CPU is 5.3 ms on one and up to 10.5 ms on another (dec-ghxnrr). Seven runs on the slower kind would pass 1.5 times with nothing changed. Sizes do not depend on the runner.

Limits:
- Binary size: under 28 MB on Linux, 10% over the 25.34 MB CI built on 2026-12-13, in `scripts/cold-start.py`. Not limited elsewhere, where the file format adds its own size.
- Peak memory: the first sync of 5,000 files stays under 40 MB on Linux, `PEAK_LIMITS_MB` in `scripts/bench-scale.py`: 1.25 times the 31.6 MB CI's x86_64 runner printed on 2026-12-16. It is set for that runner: v0.0.35 gave 44 to 48 MB in containers on a Mac, so a run there can go over with nothing wrong. Holding every file's text, the fault it is there for, would pass it many times over.

Not chosen: a data branch or file on main, which needs a bot that pushes past the signed-commit rule; an issue opened by the workflow, which needs a write token where a failed run already tells the owner; comparing each pull request with main, whose runner may be of another kind.
