+++
id = "int-q33ghc"
kind = "intent"
title = "Installed skills follow the binary: update refreshes them, stale ones are named"
created = "2026-11-29"
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-cli/src/update.rs"]
tags = ["init"]
+++

ac1: `ktb init` stamps `.ktesio/installed`; a rerun with the same packaged files leaves it alone.
ac2: `ktb update` refreshes the repo it runs in, for its configured hosts, and says so.
ac3: a stale or missing stamp shows as `skills` in `status`, a doctor row and one stderr line at a terminal; piped output stays clean.
ac4: a stamp from a newer ktb says `ktb update`, and `init` won't write older files over it.
