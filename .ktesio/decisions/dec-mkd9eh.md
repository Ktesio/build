+++
id = "dec-mkd9eh"
kind = "decision"
title = "At the cap, ask first and pause by default"
created = "2026-11-28"
links = ["implements:int-he1e1r"]
paths = ["crates/ktesio-cli/src/ask.rs", "crates/ktesio-hosts/src/exec.rs"]
tags = ["run"]
subject = "goal-cap-question"
+++

The goal driver checks each session every 2 s. At the cap it opens a question in `goal_runs` (`ask`, `answer`) and nested runs wait before their next attempt; `ktb run --answer` or a line typed in the terminal answers it. Pause sends SIGSTOP to the session's process groups, and stopped time doesn't count toward limits. Why: Islam wants a choice before work is lost; pausing is the safe default when nobody answers.
