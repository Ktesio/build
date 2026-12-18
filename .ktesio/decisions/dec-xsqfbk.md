+++
id = "dec-xsqfbk"
kind = "decision"
title = "Keep new worktree sync below half of first sync CPU at 5,000 and 50,000 files on Linux"
created = "2026-12-18"
links = ["depends_on:dec-tbrb4j", "implements:int-gc2p19"]
paths = ["scripts/bench-scale.py"]
+++

The Linux PR run at d53d5b57 measured 0.15 times the CPU of the initial sync for a new worktree with 5,000 files. Full run 50197574782 measured 0.13 at 50,000 files with the model off and 0.09 with it on. Require less than half at both sizes on Linux. That leaves room for runner variation and the local hash check while catching a return to a full parse. The other platforms still report the figures.
