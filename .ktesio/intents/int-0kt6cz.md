+++
id = "int-0kt6cz"
kind = "intent"
title = "Unattended runs stay inside their repo and goal"
created = "2026-11-28"
links = ["depends_on:int-vj7tyd"]
paths = ["crates/ktesio-hosts/src/exec.rs", "crates/ktesio-model/src/record.rs", "crates/ktesio-guard/src/lib.rs"]
tags = ["run"]
+++

Real goal trials showed an unattended session installing Homebrew packages, `ktb init` in a nested clone writing to the outer repo, and a shaping session building a goal's parts outside its cap.
Out of scope: a full OS sandbox for hosts without one.
ac1: headless Claude and Copilot sessions are denied system package managers, global installs and toolchain changes; prompts say to stop and name a missing tool.
ac2: the repo root never lies above the enclosing git repo's root.
ac3: kb-shape only shapes, and `ktb plan` refuses tasks for a goal with unfinished parts, naming the next part.
