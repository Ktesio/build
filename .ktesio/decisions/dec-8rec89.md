+++
id = "dec-8rec89"
kind = "decision"
title = "The benchmark has a zero-token stand-in host"
created = "2026-11-26"
paths = ["bench/", "scripts/bench-e2e.py"]
tags = ["bench"]
subject = "bench-solution"
+++

bench/<fixture>/{repo,accept,solution,fixture.json}. --host solution sets [run] cmd to bench/solve.py, which copies the reference solution for KTESIO_TASK_IDX. BENCH_FAIL_FIRST and BENCH_FAIL_TIER force the retry and escalation paths. CI runs all three variants, so the run loop is tested end to end without model spend; real hosts run on a developer machine.
