+++
id = "int-rxnxk1"
kind = "intent"
title = "ktb run drives OpenCode headless and reads its token use"
created = "2026-12-07"
links = ["depends_on:int-qgbqyf"]
supersedes = ["int-hw0xcs"]
paths = ["crates/ktesio-hosts/src/exec.rs"]
tags = ["hosts"]
+++

`ktb run` and goal runs can hand tasks to OpenCode headless, as they do for the other hosts, so an OpenCode user can build a slice unattended and see what each task cost. Checked on OpenCode 2.4.5: `opencode run --format json` prints one JSON event per line, and each `step_finish` event's `part` carries `tokens` (input, output, reasoning, cache read and write) and `cost`, so usage is read, not estimated.

Out of scope: OpenCode's interactive subagent dispatch from `plan`; OpenCode releases before 2.

ac1: A task run on opencode starts `opencode run --standalone --archived --format json --auto` with the task prompt, adding `--model <provider/model>#<effort>` only when the task's tier sets a model, and with `OPENCODE_CONFIG_CONTENT` holding one bash deny rule per DENY entry (dec-1zy47j); proved with a fake `opencode` on PATH that records its argv and environment.
ac2: The reply is the text of the run's `text` events, and token use is the sum over its `step_finish` events (input plus cache read and write as input, output plus reasoning as output) with cost summed from `cost`; shown in `verify` and `digest` like the other hosts.
ac3: A non-zero exit, a killed run or output with no `step_finish` is reported as a failed or unmetered attempt with its output, like the other hosts.
ac4: `ktb run --host opencode` and a repo whose only host is opencode run on OpenCode, and the docs' run and hosts pages list how OpenCode is driven.
