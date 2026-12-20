+++
id = "int-2txhcz"
kind = "intent"
title = "Compare code changes and record creation on the same UTC day"
created = "2026-12-19"
paths = ["crates/ktesio-verify/src/check.rs"]
+++

A check just after local midnight can report code as stale even when it was committed with its record. Record dates are UTC, so the date from the commit should be comparable.

Out of scope: altering unrelated commands, adding dependencies or reducing existing safeguards.

ac1: A commit made ahead of UTC crossing midnight does not make a same-UTC-day record stale. Test with a fixed offset and timestamp.
ac2: A commit behind UTC on a following UTC day still triggers drift. Preserve path handling, confirmation and the existing daily granularity.
