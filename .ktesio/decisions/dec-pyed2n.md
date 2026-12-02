+++
id = "dec-pyed2n"
kind = "decision"
title = "check --confirm keeps a stale answer as blob ids in .ktesio/confirmed"
created = "2026-12-01"
links = ["implements:int-9q5cxy"]
paths = ["crates/ktesio-verify/src/confirm.rs"]
tags = ["check"]
+++

`ktb check --confirm <id> [--note T]` answers a `stale` finding without a new record. It writes `.ktesio/confirmed/<id>.toml`: the date, the note, and each file under the record that changed after it was written with its git blob id (`git hash-object`). The next confirm of the id overwrites it. `check` drops from a record's stale files the ones whose content is still that blob, so the finding comes back only when one of them changes again. In the repo, not the cache: other worktrees, teammates and CI see it, and a blob id survives a squash or rebase where a commit id does not. Command only: the `check` tool schema stays within its budget, and agents can run the command. Not chosen: a stamp in the cache (one checkout only), a supersede that restates the record (a record and a citation hop for nothing), and narrower matching by the lines a body mentions or an `ignore_paths` field, left for later. Why: answered stale warnings piled up and hid real ones.
