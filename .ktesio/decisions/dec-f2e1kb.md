+++
id = "dec-f2e1kb"
kind = "decision"
title = "The committed stamp names the newest ktb that wrote or checked a repo's skills"
created = "2026-11-30"
links = ["implements:int-qnbw3d"]
supersedes = ["dec-k2y4mv"]
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-cli/src/init.rs"]
tags = ["init"]
subject = "installed-stamp"
+++

`ktb init` writes `.ktesio/installed`: its version and a compile-time hash of the packaged skills, agents and rules. It is committed, so it describes the skills beside it in every clone. A different hash is stale: `status` carries a `skills` note, doctor a row, a terminal one stderr line; a piped call pays one isatty. An init over every configured host also writes its version over an older one with the same hash, and `ktb update` refreshes such a repo, so the stamp names the newest ktb that wrote or checked the files; a newer version stays. A stamp with another hash from a newer ktb asks for that ktb and stops `init`, so teammates on different versions don't rewrite each other's skills. The updater calls the installed binary's `init` for the configured hosts, skipped under sudo; `init --host auto` also takes configured hosts, and `init` never writes through a link that leaves the repo. Why not a stamp in the cache: a pull changes the skills, not the cache. Why the version moves: a gate that reads the pinned version from the stamp failed after a release that kept the files.
