+++
id = "dec-ntp1hs"
kind = "decision"
title = "Coverage reports without the profile files it cannot read"
created = "2026-12-16"
links = ["implements:int-asf52b", "depends_on:dec-c68xj5"]
paths = [".github/workflows/ci.yml"]
tags = ["ci", "test"]
subject = "coverage-broken-profile"
+++

CI's coverage job sets `LLVM_PROFDATA_FLAGS=--failure-mode=all`, so `llvm-profdata` names a `.profraw` it cannot read in a warning and merges the rest. It still fails when no profile can be read, and the 90% floor (dec-c68xj5) and a failing test still fail the job.

Why: some tests kill a spawned `ktb` with SIGKILL, and one killed while it writes its profile leaves a file with a broken header. By default one such file fails the merge after every test has passed, which turned main red once. The figure can only drop by the lines that one process reached alone, and the floor still holds it.

Checked 2026-12-16 with cargo-llvm-cov 0.9.1 on one crate: with a junk, an empty and two cut files added, the report failed with "no profile can be merged" without the flag, and with it named three of them (an empty file is skipped in silence) and printed the figure.

Not chosen: a step that runs `llvm-profdata show` on each file and deletes the bad ones. It does the same in more steps, and misses a file that a still running `ktb` breaks between that step and the merge.
