+++
id = "int-9q5cxy"
kind = "intent"
title = "A stale record found still true can be confirmed until its code changes again"
created = "2026-12-01"
paths = ["crates/ktesio-verify/src/confirm.rs", "crates/ktesio-verify/src/check.rs"]
tags = ["check"]
+++

A person who reads a `stale` record and finds it still true can say so once, and `check` stops naming it for that change.
ac1: `ktb check --confirm <id> [--note T]` writes `.ktesio/confirmed/<id>.toml` with each file under the record that changed after it was written and that file's git blob id, and `check` then names the record for none of them
ac2: when one of those files changes again, committed or not, the record is named again for it, in both scopes
ac3: the record is never edited, and the confirmation is of the content, so it survives the commit, a squash or a rebase
ac4: an unknown id, a record kind that gets no `stale`, a record with nothing changed under it and `--note` without `--confirm` are usage errors that write nothing; the `check` tool's schema is unchanged
