+++
id = "int-3qgh60"
kind = "intent"
title = "Show changed links for review and keep execution blocked"
created = "2026-12-30"
paths = ["crates/ktesio-cli/src/workflow.rs"]
+++

Report exact changed links and targets without following them. Require operator review outside execution and keep submodules and changed links blocked. See #440.

Out of scope: bypassing verification, changing tracker settings or granting execution.

ac1: A generated Claude link and unsafe targets are identifiable in a read-only inspection. Neither allows dispatch.
