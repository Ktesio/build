+++
id = "int-hw0xcs"
kind = "intent"
title = "ktb run drives OpenCode headless"
created = "2026-12-07"
links = ["depends_on:int-qgbqyf"]
paths = ["crates/ktesio-hosts/src/exec.rs"]
tags = ["hosts"]
+++

`ktb run` and goal runs can hand tasks to OpenCode headless, as they do for the other hosts, so an OpenCode user can build a slice unattended.

Out of scope: reading token counts from OpenCode output (it documents none), OpenCode's interactive subagent dispatch.

ac1: A task run on opencode starts `opencode run` with the task prompt, adding `--model <provider/model>#<effort>` only when the task's tier sets a model (proved with a fake `opencode` on PATH).
ac2: Token counts for an opencode run are estimated from the pack and prompt sizes and labelled estimated in `verify` and `digest`.
ac3: A non-zero exit or a killed `opencode run` is reported as a failed attempt with its output, like the other hosts.
