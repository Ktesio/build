+++
id = "int-3e37da"
kind = "intent"
title = "Reconcile assumption scope when unfinished task paths change"
created = "2026-12-30"
paths = ["crates/ktesio-guard/src/lib.rs"]
+++

Refresh generated unpublished assumption paths on amendments and keep shared, committed and manually scoped records safe. See #437.

Out of scope: bypassing verification, changing tracker settings or granting execution.

ac1: Moving and adding files refreshes generated scope across dependents. Existing committed or custom scope stays intact with correction guidance.
