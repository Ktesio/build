+++
id = "int-q33ghc"
kind = "intent"
title = "Installed skills follow the binary, and stale ones are named"
created = "2026-11-29"
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-cli/src/update.rs"]
tags = ["init"]
+++

ac1: `ktb init` stamps `.ktesio/installed`; a rerun with the same packaged skills leaves it alone.
ac2: `ktb update` also refreshes the skills where it runs, for the configured hosts, and says so.
ac3: a stale or missing stamp shows as `skills` in `status`, a doctor row and one stderr line at a terminal; piped output stays clean.
ac4: a stamp from a newer ktb asks for that ktb, and `init` won't write older skills over it.
