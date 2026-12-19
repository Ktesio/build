+++
id = "dec-2fvv0a"
kind = "decision"
title = "Verify reads citations after controls and preserves Git pathspec syntax"
created = "2026-12-19"
links = ["implements:int-875yf7", "depends_on:dec-vmamxk", "depends_on:dec-kqxya8"]
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-model/src/progress.rs", "crates/ktesio-model/src/scan.rs"]
tags = ["verify", "status"]
+++

Run the single citation search after controls. A passing control can overwrite the only citing test before staging. Verify filters the paths in grep output and in omitted changes with the same root check as the progress cache.

Keep Git pathspec syntax enabled for the internal searches, the omitted-file diff and the path lists that verify sends to Git. With GIT_LITERAL_PATHSPECS=1, Git reads :(exclude) and :(literal) as filename text. A full search then counts managed examples, a cache miss skips real tests and staging can fail. The override stays on the Git calls that use this syntax. Task checks and controls retain their environment.
