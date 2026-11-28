+++
id = "dec-19exsh"
kind = "decision"
title = "Verify stops on a missing tool"
created = "2026-11-28"
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["run"]
subject = "verify-missing-tool"
+++

A failing check whose output says a tool is missing (`sh: x: command not found`, `make: x: No such file`, `No module named m` for `-m m`) sets next to stop. Why: headless sessions may not install, so retries and escalation only repeat it. An identical repeat is not stopped: the ladder already caps it at three, and a stronger model may still fix it.
