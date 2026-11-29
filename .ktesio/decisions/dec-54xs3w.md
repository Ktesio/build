+++
id = "dec-54xs3w"
kind = "decision"
title = "Terminal output is tested through script(1), not a pty crate"
created = "2026-11-29"
links = ["implements:int-1kneyg"]
paths = ["crates/ktesio-cli/tests/commands.rs"]
tags = ["test"]
+++

Terminal-only output (human screens, the y/N question, the stale-skills line on stderr) is tested by wrapping `ktb` in `/usr/bin/script` for a pseudo-terminal: `script -q /dev/null ktb ARGS` on macOS, `script -qec "ARGS" /dev/null` on Linux. `ktb` prints JSON whenever stdout is not a terminal.

Why: no new crate; macOS and util-linux ship `script`. Set `KTESIO_NO_UPDATE_CHECK=1`, strip `\r` and the echoed `^D`, and type an answer only once its question shows. Helper: `Sandbox::tty` in `crates/ktesio-cli/tests/commands.rs`.
