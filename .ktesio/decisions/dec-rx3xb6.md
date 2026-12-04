+++
id = "dec-rx3xb6"
kind = "decision"
title = "Moves engine: first listed event wins, a self-move is skipped"
created = "2026-12-04"
supersedes = ["asm-yhazyn"]
paths = ["crates/ktesio-model/src/moves.rs", "crates/ktesio-model/src/record.rs"]
+++

Holds: moves::due takes the first fired event listed in the status's own `on` and skips a self-move (dec-m4b1kp). Out of date below: moves::write and sync are now wired to plan, verify --commit, sync and record --state; and moves::same_intent, not same_but_status, leaves out only the last non-blank Moved: line of a record tagged moved-by-ktb (dec-n6nd8d).

moves::due walks a status's `on` Vec in table order and takes the first fired event whose target differs from the status itself; one move per intent per run. same_but_status strips `Moved:` lines before comparing bodies. moves::write and sync are not yet wired to any command.
