+++
id = "les-djtk2h"
kind = "lesson"
title = "Mark non-executable test copies or write the fixture as text"
created = "2026-12-20"
paths = ["crates/ktesio-cli/tests/workflow"]
tags = ["test"]
+++

The exec_writes test flags every fs::copy call in tests, including a TOML confirmation copied to a second record ID. Write text fixtures with read_to_string and write, or explain a non-executable copy with the required comment. Executable fixtures still use the child-process helpers in tests/support/exe.rs.
