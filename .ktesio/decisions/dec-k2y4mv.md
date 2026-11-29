+++
id = "dec-k2y4mv"
kind = "decision"
title = "A committed stamp says which ktb wrote a repo's skills"
created = "2026-11-29"
links = ["implements:int-q33ghc"]
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-cli/src/update.rs"]
tags = ["init"]
subject = "installed-stamp"
+++

`ktb init` writes `.ktesio/installed`: its version and a compile-time hash of the packaged skills, agents and rules. The file is committed, so it describes the files beside it in every clone, and it changes only when they do. A different hash is stale: `status` carries a `skills` note, doctor a row, a terminal one stderr line; a piped run pays one isatty. `ktb update` runs the installed binary's `init` for the repo's configured hosts. A stamp from a newer ktb says `ktb update` and stops `init`, so teammates on different versions don't rewrite each other's files. `init --host auto` also takes configured hosts. Why not a stamp in the cache: a pull changes the files, not the cache.
