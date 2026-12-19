+++
id = "dec-gktbhz"
kind = "decision"
title = "doctor says no for a ktb on PATH that can't run"
created = "2026-12-16"
links = ["implements:int-6215cs", "depends_on:dec-sxsw25"]
paths = ["crates/ktesio-cli/src/doctor.rs", "crates/ktesio-hosts/src/detect.rs"]
tags = ["doctor"]
+++

The `on PATH` row of doctor is `no`, so doctor exits 3, when the first `ktb` can't be started, or when its `--version` fails and prints no version. It was `yes` for both, while every host that started `ktb mcp` failed.

A failed start alone is not enough as the test: on macOS the system hands a file that is no program to a shell, so a broken binary "starts" and exits with 126 or 127, and a binary whose libraries are missing starts and fails on Linux. A file someone still writes (ETXTBSY on Linux, an install under way) is tried again for a second.

Left as `yes` with no version: a `ktb` that is slow or prints something else, and a mise shim (a file under `shims/` in mise's data folder, not the binaries under `installs/`) that fails, since doctor asks it with auto-install off and mise may install the pinned version when a host starts it.
