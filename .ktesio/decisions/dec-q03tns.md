+++
id = "dec-q03tns"
kind = "decision"
title = "Tests write the programs they run from a child process"
created = "2026-12-16"
links = ["implements:int-asf52b"]
paths = ["crates/ktesio-cli/tests/support/exe.rs", "crates/ktesio-cli/tests/exec_writes.rs"]
tags = ["test"]
+++

A file a test runs, such as a stand-in host, a git hook, a shim or a copy of `ktb`, is written by a child process: `write_exe` and `copy_exe` in `crates/ktesio-cli/tests/support/exe.rs`, which other crates' tests include by path. `crates/ktesio-cli/tests/exec_writes.rs` reads every file under a `tests` folder, shared helpers included, and every `src` file with unit tests. It fails on a literal mode that lets the owner write and run, on the `chmod` program and, under `tests`, on any `fs::copy`, since a copy keeps the mode. A folder or a file that never runs says so in a `// Not run:` line above.

Why: tests of one binary run on threads. While one thread holds the file open for writing, a process another thread starts inherits a copy of the descriptor until its exec, and Linux refuses to run a file that is open for writing (ETXTBSY). When `ktb` was the one running it, the error turned into a wrong answer, so the failure named something else. In a Linux container, 8 threads that each write and run 25 scripts hit it in 20 of 20 runs; written by a child, in none of 20.

It costs one `sh` per stand-in, a few milliseconds.

Not chosen: trying again on that error, which three files did: it only helps where the test itself starts the file. Writing to a temp name and renaming: the copied descriptor points to the same file.
