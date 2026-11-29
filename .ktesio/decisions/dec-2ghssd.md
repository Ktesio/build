+++
id = "dec-2ghssd"
kind = "decision"
title = "Plan reads each check and never runs it; ux and copy lenses follow content"
created = "2026-11-29"
links = ["depends_on:int-czntxr"]
paths = ["crates/ktesio-guard/src/vet.rs", "crates/ktesio-verify/src/quiet.rs"]
tags = ["guard", "verify"]
subject = "check-vetting"
+++

`plan` vets a check by reading it: `sh -n`, then its words. It refuses one that does not parse or that runs a file from outside the repo, and returns softer doubts in `warn`: an empty option value or argument, an unset variable, a command not on PATH, an outside or absolute path. It is not run: a check fails before its work by design, may be slow and may write. When unclear it stays silent, since a wrong refusal has no way around. Why: a shell-mangled check and a scratchpad script both got as far as verify.

A UI file whose text equals HEAD's once comments and whitespace are stripped raises neither the ux nor the copy lens; anything unclear counts as code. Why: path alone flagged comment-only edits.
