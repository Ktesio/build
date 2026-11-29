+++
id = "int-czntxr"
kind = "intent"
title = "Plan vets each check; the copy flag reads the change"
created = "2026-11-29"
paths = ["crates/ktesio-guard/src", "crates/ktesio-verify/src"]
tags = ["guard", "verify"]
+++

Field feedback: a copy flag on comment-only edits, a check that ran a scratchpad script, and a check the shell had mangled reaching verify.
ac1: verify raises the ux and copy lenses only when a UI file changed outside its comments.
ac2: plan refuses a check that runs a file from outside the repo and warns on other outside or absolute paths.
ac3: plan refuses a check `sh` can't parse and warns on an empty option value, an empty argument, an unset variable or an unknown command.
