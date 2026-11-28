+++
id = "dec-gh446r"
kind = "decision"
title = "A goal's cap spans its reruns"
created = "2026-11-28"
paths = ["crates/ktesio-cli/src/goal.rs"]
tags = ["run"]
subject = "goal-cap-reruns"
+++

The cap counts the spend of every run of the goal; `--reset-spend` stops counting earlier runs. Why: Islam chose a per-goal cap.
