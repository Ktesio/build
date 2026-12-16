+++
id = "dec-htxs5c"
kind = "decision"
title = "Records a newer ktb wrote are read without what is unknown, and never written back"
created = "2026-12-16"
links = ["implements:int-755psf", "touches:dec-24wx6z", "touches:dec-et9cxy"]
paths = ["crates/ktesio-model/src/newer.rs", "crates/ktesio-model/src/record.rs", "crates/ktesio-verify/src/check.rs"]
tags = ["records"]
subject = "newer-records"
+++

A record with a front matter key, a kind or a link relation this ktb does not know loads when `.ktesio/installed` names a newer ktb: its supersedes and links count, and search and packs show it. The unknown part is left out and named (`Record.newer`); the rest must still be valid. Without that stamp it stays invalid, as a typo is, and the error adds that a newer ktb may have written it.

Why: an older ktb (a teammate, CI, an old `ktb mcp`) skipped such a record, so the decision it replaced came back into packs, `status` told agents to fix a valid file, and `check` failed CI. The stamp is committed, so a clone sees it, as dec-et9cxy's hint uses it. ktesio.toml stays strict (dec-24wx6z): a config key may hold work back, and an older ktb must not guess past it.

Read, never written back: a record written from one would lose the unknown part. So `--state`, `--map-status`, `accept`, import and a superseding record of the same kind fail (exit 3) before writing, and a status move skips it, so it cannot stop a commit. The reply of the command that caused the move names it, and it waits in sync's mark: every `sync` names it until a ktb that reads the whole record makes it, or the intent leaves that status. `record --fresh`, or a decision that drops an intent, takes nothing from it and is allowed.

A new kind has a folder of its own: folders under `.ktesio/` are looked through for files named as record ids, only with a newer stamp. It loads as `Kind::Unknown`, which is not in `Kind::ALL`: no work is offered from it and no rule of a known kind applies. One that does not read is skipped, not called invalid, and a link to an id of an unknown kind is never a broken link: the record may be where this ktb does not look.

A control's `check` runs without the unknown field, and `verify` says so in `flags` and in the failure: skipped, the control would guard nothing and nobody would know; failing without that word, it would send an agent after code that may be right.

The index's record listing and the MCP server's kept records follow the stamp, so a changed stamp alone is seen. `check` gives one `newer-ktb` warning for all such records, not one each.

Cost: valid records are parsed once as before; a load of every kind stats the stamp. Not chosen: reading unknown fields everywhere, which hides typos.
