+++
id = "int-ymvdz3"
kind = "intent"
title = "A triage verdict routes only the task it was given for"
created = "2026-12-11"
paths = ["crates/ktesio-guard/src/route.rs", "crates/ktesio-guard/src/lib.rs"]
tags = ["routing"]
+++

Issue #267: `plan` cached a `ktb-triage` verdict by task kind and gave its tier and effort to a later, different task of that kind (`why`: "cached triage verdict for chore"), so that task ran on another task's verdict without being triaged.

ac1: a triage verdict sets the tier and effort of the task it was given for only; a later task of the same kind keeps the tier its own signals give, and none of the verdict's effort.
ac2: such a later task is not sent to triage, and its `why` names the task whose verdict spared it.
ac3: re-planning a slice keeps a triaged task's verdict while its goal, files and check are unchanged, and drops it when one of them changes.
ac4: verdicts by kind that earlier builds stored are not read.
