+++
id = "dec-36a59r"
kind = "decision"
title = "The install stamp also moves after an init that leaves current hosts out"
created = "2026-11-30"
links = ["implements:int-pe56xj"]
supersedes = ["dec-f2e1kb"]
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-cli/src/init.rs"]
tags = ["init", "unattended"]
subject = "installed-stamp"
+++

`ktb init` writes `.ktesio/installed`: its version and a compile-time hash of the packaged skills, agents and rules, committed beside them. A different hash is stale: `status` carries a `skills` note, doctor a row, a terminal one stderr line. The stamp says every host in `ktesio.toml` has what this ktb writes. An init over all of them writes it; an init whose `--host` leaves some out then plans those dry and writes it the same way when they would change nothing (a `.codex/config.toml` deleted in a commit stays deleted and counts as nothing), else keeps it, and its step names the hosts behind and `ktb init --host <them>`. Over an older version with the same hash it writes its own, so the stamp names the newest ktb that wrote or checked the files; a newer version stays. A stamp with another hash from a newer ktb stops `init`. `ktb update` refreshes with the listed hosts; `init` never writes through a link that leaves the repo. Why not only full inits: heronis.run names three of four hosts on purpose, and its stamp never moved. Why not every init: a host left out may still hold an older ktb's files.
