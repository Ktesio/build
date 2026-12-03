+++
id = "int-dzytge"
kind = "intent"
title = "check reads a new record as no change to a record over its folder"
created = "2026-12-03"
paths = ["crates/ktesio-verify/src/check.rs", "crates/ktesio-verify/src/confirm.rs"]
tags = ["check"]
+++

A record whose `paths` cover a records folder is no longer made `stale`, nor unconfirmed, by each new record written there (#196).
ac1: a record file under `.ktesio/` that is new since a decision, contract, control or assumption covering it (not committed, added in the same commit, or in one that commit does not reach), its own file included, is no change for its `stale` finding, in both scopes
ac2: an edit or deletion of a record file that was there before the record still makes it `stale`, and a new file in any other folder still does
ac3: `ktb check --confirm` lists no new record files, refuses a record with only new records under it, and a confirmed record over a records folder stays confirmed as records are added
