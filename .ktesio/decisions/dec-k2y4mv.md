+++
id = "dec-k2y4mv"
kind = "decision"
title = "A committed stamp says which ktb wrote a repo's skills"
created = "2026-11-29"
links = ["implements:int-q33ghc"]
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-cli/src/init.rs"]
tags = ["init"]
subject = "installed-stamp"
+++

`ktb init` writes `.ktesio/installed`: its version and a compile-time hash of the packaged skills, agents and rules. It is committed, so it describes the skills beside it in every clone, and it changes only when they do. A different hash is stale: `status` carries a `skills` note, doctor a row, a terminal one stderr line; a piped call pays one isatty. The updater then calls the installed binary's `init` for the configured hosts. A stamp from a newer ktb asks for that ktb and stops `init`, so teammates on different versions don't rewrite each other's skills. `init --host auto` also takes configured hosts. That refresh is skipped under sudo, and `init` never writes through a link that leaves the repo. Why not a stamp in the cache: a pull changes the skills, not the cache.
