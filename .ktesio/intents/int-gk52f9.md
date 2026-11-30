+++
id = "int-gk52f9"
kind = "intent"
title = "check names intents an old import cut at 20 checks"
created = "2026-11-30"
paths = ["crates/ktesio-verify/src/check.rs"]
tags = ["check"]
+++

Imports before 0.0.5 kept 20 checks of a long intent and wrote `(N more in <path>)` for the rest. A repo imported then still holds those cut records, and nothing says so.
ac1: `check` warns `cut-checks` about an active intent, imported from `<path>`, whose body has a `(N more in <path>)` line right after an `acN:` line; the finding names the id, the title, N and the path, and says a re-import of that document restores every check.
ac2: no finding for a superseded or dropped intent, one with no such source, for those words inside a check, or for such a line with no check before it.
