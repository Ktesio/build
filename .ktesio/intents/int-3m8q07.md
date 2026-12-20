+++
id = "int-3m8q07"
kind = "intent"
title = "Ignore successful Node summaries when learning from mixed test gates"
created = "2026-12-19"
paths = ["crates/ktesio-verify/src/log.rs", "crates/ktesio-verify/src/lib.rs"]
+++

A passing earlier suite can print a zero failure count followed by a different failing suite. The first summary gives a misleading reason to retry.

Out of scope: altering unrelated commands, adding dependencies or reducing existing safeguards.

ac1: In a mixed gate, ignore Node zero-failure output and select the later Vitest assertion, including when a failed file header precedes it.
ac2: Keep a nonzero failure count as usable evidence in the absence of a better diagnostic. A success-only summary must never be reported as a failure reason.
