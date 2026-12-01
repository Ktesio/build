+++
id = "int-wfxgwb"
kind = "intent"
title = "record --state reads nothing from stdin"
created = "2026-12-01"
paths = ["crates/ktesio-cli/src/restate.rs"]
+++

`ktb record intent --supersedes ID --state S` read stdin to its end whenever stdin was not a terminal. An agent's shell leaves stdin an open pipe that never closes, so the command never returned there. A restate keeps everything but the status tag, so it has no body to read.
ac1: `ktb record intent --supersedes ID --state S` reads nothing from stdin: it finishes while stdin is an open pipe that is never closed, and a body sent on stdin is not used.
ac2: the restated intent keeps the old record's body, and `--title` still replaces its title.
