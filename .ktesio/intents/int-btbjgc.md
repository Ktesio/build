+++
id = "int-btbjgc"
kind = "intent"
title = "A stale repo says what ktb init would change"
created = "2026-11-29"
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-cli/tests/stamp.rs"]
tags = ["init"]
+++

ac1: with a stale or missing `.ktesio/installed`, doctor's `installed files` row names the files `ktb init` would create, update or remove: the first four and a count of the rest. With only the stamp behind, or a stamp from a newer ktb, it names none.
ac2: the `skills` note of `status` and the stderr line point at `ktb init --dry-run`, and still read only the stamp.
ac3: asking writes nothing, and the files named are the ones `ktb init` with no `--host` then changes: the same hosts, the configured ones and the detected ones.
