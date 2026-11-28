+++
id = "dec-mkd9eh"
kind = "decision"
title = "At the cap a goal session pauses unless kept"
created = "2026-11-28"
links = ["implements:int-he1e1r"]
paths = ["crates/ktesio-cli/src/cap.rs", "crates/ktesio-hosts/src/exec.rs"]
tags = ["run"]
subject = "goal-cap-choice"
+++

The driver polls each goal session every 2 s; at the cap it holds nested attempts and waits `cap_wait_s` for keep, pause or kill, then pauses (SIGSTOP of its process groups, not counted toward limits). Why: Islam's call.
