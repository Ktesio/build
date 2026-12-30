+++
id = "int-xm6pp5"
kind = "intent"
title = "Explain which questions block a workflow task"
created = "2026-12-30"
paths = ["crates/ktesio-cli/src/workflow.rs"]
+++

Match questions against explicit intent links, global scope and relevant paths. Keep pending plan questions separate and explain each applicable blocker. See #441.

Out of scope: bypassing verification, changing tracker settings or granting execution.

ac1: Inspect distinguishes unrelated paths, direct links and global holds, including changes outside the task list.
