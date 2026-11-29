+++
id = "dec-54xs3w"
kind = "decision"
title = "Terminal output is tested through script(1), not a pty crate"
created = "2026-11-29"
links = ["implements:int-1kneyg"]
paths = ["crates/ktesio-cli/tests/commands.rs"]
tags = ["test"]
+++

Tests that check what a person sees at a terminal (the human screens, prompts, the stale-skills stderr line) run ktb under `/usr/bin/script`, which gives it a pseudo-terminal: `script -q /dev/null ktb ARGS` on macOS, `script -qec "QUOTED ARGS" /dev/null` on Linux (util-linux; exit code passed through by -e). ktb picks JSON whenever stdout is not a terminal, so a pipe can never reach those lines.

Rules: set KTESIO_NO_UPDATE_CHECK=1 (a terminal run would otherwise start the update check); put sh in the sandbox PATH when verify runs commands; strip \r and macOS's echoed ^D; type an answer only after its prompt is on screen and keep stdin open until the run ends, since an EOF right behind the answer can lose it on macOS. Why not a pty crate: no new dependency; script ships with macOS and every Ubuntu image (bsdutils). Helper: `Sandbox::tty` / `tty_answer` in crates/ktesio-cli/tests/commands.rs.
