+++
id = "qst-ddkkz5"
kind = "question"
title = "How do headless OpenCode runs get the machine-wide deny list?"
created = "2026-12-07"
links = ["touches:int-hw0xcs"]
paths = ["crates/ktesio-hosts/src/exec.rs"]
tags = ["hosts"]
+++

Headless sessions get a deny list for machine-wide installs (dec-m9ae4g). `opencode run` documents no flag for permissions, and OpenCode's rules live in its config files. How should a headless OpenCode run get that deny list without changing the user's interactive OpenCode setup: a per-run config overlay (if `opencode run` accepts one; check `opencode run --help`), an environment variable, or rules written into `.opencode/opencode.json` for every session?
