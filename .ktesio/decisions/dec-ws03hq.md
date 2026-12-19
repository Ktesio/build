+++
id = "dec-ws03hq"
kind = "decision"
title = "flag"
created = "2026-12-19"
links = ["depends_on:int-ed2rw5"]
supersedes = ["asm-nrkb72"]
paths = ["crates/ktesio-hosts/src/exec.rs"]
tags = ["hosts", "mcp", "resilience", "routing", "run", "test"]
+++

At 49bf4b7e, tree_print passes --no-optional-locks directly. only_a_status_that_may_lock_drops_a_lock confirms that status invocation is read-only.

Pass --no-optional-locks on the command line rather than GIT_OPTIONAL_LOCKS=0 in the env, as the plan names the flag

Assumed: flag
