+++
id = "asm-62gpa1"
kind = "assumption"
title = "status-* tags"
created = "2026-11-28"
paths = ["crates/ktesio-cli/src/doctor.rs", "crates/ktesio-cli/src/import.rs", "crates/ktesio-cli/src/main.rs", "crates/ktesio-cli/tests/cli.rs"]
tags = ["migrate", "naming", "release"]
confidence = 0.85
leash = 50
+++

Build state is carried as tags status-open, status-in-progress, status-done, status-dropped (tags allow only [a-z0-9-]); front matter status wins over sprint-status.yaml

Assumed: status-* tags
