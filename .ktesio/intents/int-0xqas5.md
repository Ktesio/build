+++
id = "int-0xqas5"
kind = "intent"
title = "status tree signals skip the paths set aside by [index] skip"
created = "2026-12-12"
paths = ["crates/ktesio-model/src/progress.rs"]
+++

`status --left` counted TODO markers and skipped tests in paths the repo had set aside with `[index] skip` (a vendored library, generated sources), so its tree signals named lines nobody here owns.

Out of scope: the built-in folders tree signals already skip.

ac1: `status --left`, and the `next` of a repo with no intents, drop matches under an `[index] skip` path or glob from the `marker`, `skipped-test` and `unchecked` signals, matched as the index matches them.
ac2: a test under an `[index] skip` path that cites `int-xxxxxx#acN` still counts for that check.
ac3: `docs/content/docs/status.md` and `configuration.md` say so.
