+++
id = "int-nsn91y"
kind = "intent"
title = "Superseding a decision lists the commits and tasks built on it"
created = "2026-12-11"
links = ["depends_on:dec-cz1jfa"]
supersedes = ["int-xyvbzs"]
paths = ["crates/ktesio-model/src/ops.rs", "crates/ktesio-cli/src/main.rs"]
+++

A person replacing a decision should see what the old choice shaped before deciding what the new direction must revisit (dec-cz1jfa).

Out of scope: reverting or re-planning from that list.

ac1: `ktb record decision --supersedes DEC --json` replies with `built_on`, listing each commit on HEAD since DEC was created that touches one of DEC's `paths`, with its sha, subject and `Ktesio-Task` id when it has one.
ac2: `built_on` also lists the unfinished tasks in this checkout's run state whose files fall under DEC's `paths`, the same rule `plan` uses to attach a decision to a task, by task id.
ac3: in a terminal, the reply prints one line per commit under `Built on DEC:`, and the tree and index are unchanged.
ac4: a superseded decision with no paths and no matching tasks gives an empty `built_on` and no error; a superseded record of another kind gives no `built_on`.
