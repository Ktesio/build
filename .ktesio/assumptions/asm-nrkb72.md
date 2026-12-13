+++
id = "asm-nrkb72"
kind = "assumption"
title = "flag"
created = "2026-12-13"
links = ["depends_on:int-ed2rw5"]
paths = ["crates/ktesio-hosts/src/exec.rs"]
tags = ["hosts", "mcp", "resilience", "routing", "run", "test"]
confidence = 0.9
leash = 50
+++

Pass --no-optional-locks on the command line rather than GIT_OPTIONAL_LOCKS=0 in the env, as the plan names the flag

Assumed: flag
