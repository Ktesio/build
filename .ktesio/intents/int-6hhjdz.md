+++
id = "int-6hhjdz"
kind = "intent"
title = "Changelogs and shared ledgers stay out of the paths plan and reject write"
created = "2026-12-08"
paths = ["crates/ktesio-guard/src/lib.rs", "crates/ktesio-model/src/config.rs", "crates/ktesio-verify/src/digest.rs"]
tags = ["check"]
+++

`plan` gave the record it writes for a call the files of every task built on it, shared append-only files included: `CHANGELOG.md`, release notes, a deferred-work ledger. `ktb check` then called the record `stale` on the next line anyone appended to one of them: in one repo 22 of 36 such records went stale within five days, 16 still true. The "Rejected:" decision copied the same paths and went stale again on the next changelog line (#227; #196 was the same for records folders).

Out of scope: records already written; `paths` given by hand with `ktb record`.

ac1: the `paths` plan writes on a call's record are its tasks' files less changelogs and release notes by name, anything under `.ktesio/` and `[check] shared` matches; with none left the record has no `paths`, and check gives it no `stale` or `gone`.
ac2: appending to a left-out file after the record is committed gives it no `stale` finding.
ac3: `[check] shared` takes paths or globs; the docs say an older ktb refuses a ktesio.toml that has it.
ac4: the "Rejected:" decision `ktb reject` writes has no `paths`.
