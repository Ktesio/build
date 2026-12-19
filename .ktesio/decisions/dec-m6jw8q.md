+++
id = "dec-m6jw8q"
kind = "decision"
title = "Check the Codex launch settings and tier profiles before reporting readiness"
created = "2026-12-19"
links = ["implements:int-tp7b8n", "depends_on:dec-vx43sm", "depends_on:dec-3pvwpw", "depends_on:dec-t650pa"]
paths = ["crates/ktesio-cli/src/doctor.rs", "crates/ktesio-hosts/src/install.rs"]
tags = ["doctor", "hosts"]
+++

A trusted project can still disable the ktesio server or pass arguments that start a different command. Doctor checks the enabled setting and the arguments for ktb mcp. A disabled entry keeps the CLI fallback. Refresh can repair stale arguments without changing permissions.

Doctor uses the runner's model and effort check for each configured Codex tier. Distinguish missing profiles from files that fail the check. A shared profile can serve another repo or contain manual settings, so explain the direct flags fallback for mismatches and reserve the user-level consent hint for missing files. These checks affect host readiness only.
