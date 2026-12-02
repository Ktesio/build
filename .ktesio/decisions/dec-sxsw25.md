+++
id = "dec-sxsw25"
kind = "decision"
title = "doctor compares the ktb on PATH with the cached latest version and newer copies it shadows"
created = "2026-12-01"
links = ["implements:int-8vgg6s"]
paths = ["crates/ktesio-cli/src/doctor.rs"]
tags = ["doctor"]
+++

The `on PATH` row now gives the version of the first `ktb` on PATH (`--version`, or this binary's own) and compares it with two things doctor can see offline: the latest version in the daily update check's cache file, and newer copies that lose to it (up to three later on PATH, and mise's `installs/*ktesio-build*/<version>/`). Behind the cache: partial, `run ktb update`. A newer copy shadowed: partial, naming both paths and how to put the newer one first.

Only copies in absolute PATH folders are asked, a shim with `MISE_NOT_FOUND_AUTO_INSTALL=0` so asking installs nothing. A `ktb` from mise (a shim, or a link to an install, by the rule `ktb update` uses) that reports a version mise holds is treated as chosen: it stays yes, as the daily line stays quiet for mise (dec-b06zsd). A shim reporting a version mise doesn't hold has no version set, so mise's newest is offered with `mise use -g`.

Not chosen: a fetch from doctor (the cache is enough, and doctor must work offline), or asking `mise` itself (one more process for a case the folder listing answers).
