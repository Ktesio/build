+++
id = "asm-yhazyn"
kind = "assumption"
title = "Moves engine: first listed event wins, a self-move is skipped"
created = "2026-12-04"
paths = ["crates/ktesio-model/src/moves.rs", "crates/ktesio-model/src/record.rs"]
confidence = 0.8
leash = 3
+++

moves::due walks a status's `on` Vec in table order and takes the first fired event whose target differs from the status itself; one move per intent per run. same_but_status strips `Moved:` lines before comparing bodies. moves::write and sync are not yet wired to any command.
