+++
id = "dec-19exsh"
kind = "decision"
title = "Verify stops when a check's program is not installed"
created = "2026-11-28"
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["run"]
subject = "verify-missing-tool"
+++

A failing check whose output says a program is missing (`command not found`, `No module named pytest`) answers `stop`. Why: sessions may not install software.
