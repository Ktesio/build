+++
id = "dec-dsnrsj"
kind = "decision"
title = "Signal only listed pids above 1, never ktb's own group"
created = "2026-12-12"
links = ["implements:int-ctxn13"]
paths = ["crates/ktesio-hosts/src/exec.rs", "crates/ktesio-cli/src/cap.rs"]
tags = ["run"]
+++

`listed_groups` reads a goal run's pids file for both signal paths, the session-end KILL (`kill_listed`) and the cap's STOP and CONT: a line counts only when it is a whole number above 1 that fits a `pid_t` and is none of ktb's pid, its process group (`getpgrp`), its parent (`parent_id`, the shell or agent that started it) or the parent's group (`getpgid`); the two calls are declared as safe foreign functions. Anything else is skipped without a word, as a malformed line was before. Not chosen: checking each group against the ones ktb started, since nested `ktb run` processes write the file and an agent that could forge a line can already run `kill` itself; the check is against slips such as `0`, `1` or a stray word, which turn a group kill into one aimed at ktb or at every process of the user.
