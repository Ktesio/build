+++
id = "int-xyvbzs"
kind = "intent"
title = "Superseding a decision lists the commits and tasks built on it"
created = "2026-12-11"
links = ["depends_on:dec-cz1jfa"]
paths = ["crates/ktesio-cli/src"]
+++

A person replacing a decision should see what the old choice shaped before deciding what the new direction must revisit (dec-cz1jfa).

Out of scope: reverting or re-planning from that list.

ac1: `ktb record decision --supersedes DEC --json` replies with `built_on`, listing each commit on HEAD since DEC was created that touches one of DEC's `paths`, with its sha, subject and `Ktesio-Task` id when it has one.
ac2: `built_on` also lists the planned tasks whose settled calls cited DEC, by task id.
ac3: in a terminal, the reply prints one line per commit under `Built on DEC:`, and the tree and index are unchanged.
ac4: a superseded decision with no paths and no citing tasks gives an empty `built_on` and no error; a superseded record of another kind gives no `built_on`.
