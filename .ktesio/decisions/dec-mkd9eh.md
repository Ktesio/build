+++
id = "dec-mkd9eh"
kind = "decision"
title = "At the cap a goal session pauses unless kept"
created = "2026-11-28"
links = ["implements:int-he1e1r"]
paths = ["crates/ktesio-cli/src/ask.rs", "crates/ktesio-hosts/src/exec.rs"]
tags = ["run"]
subject = "goal-cap-question"
+++

The driver polls each session every 2 s. At the cap it holds nested attempts and waits `[run] cap_wait_s` for keep, pause or kill (`goal_runs.ask`), then pauses. Pause sends SIGSTOP to the session's process groups; stopped time doesn't count toward limits. Why: Islam wants a choice before in-flight work is lost.
