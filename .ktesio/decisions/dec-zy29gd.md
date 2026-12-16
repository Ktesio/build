+++
id = "dec-zy29gd"
kind = "decision"
title = "A checkout git can't read keeps its index, and doctor says why"
created = "2026-12-16"
links = ["implements:int-t08761", "depends_on:dec-5tka2h"]
paths = ["crates/ktesio-index/src/sync.rs", "crates/ktesio-context/src/lib.rs", "crates/ktesio-cli/src/doctor.rs"]
tags = ["git"]
+++

When git can't list the files of a checkout, `sync` writes nothing, keeps the index as it was and says why in `warning`, with exit 0. Only a folder outside git is walked: in a checkout the walk took in the files git ignores (build output, local settings) and they stayed until the next good sync. Records are not copied either: one rule, nothing written, is easier to trust than half a sync. `sync --full` over a newer ktb's index asks git first and exits 3, since what it dropped could not be filled again.

`pack` and `recall --text` answer from that index and carry the `warning`. When nothing is in it (never synced, or started again for this ktb's schema) they exit 3 with git's words, as "no match" would read as "nothing was decided".

`ktb doctor` has one `git` row, and a `no` there fails doctor, since exit 3 sends people to it. It runs `git status`, not just `git --version`, so a checkout git refuses or a broken index shows. Free disk comes from `df`, which saves a dependency; Windows has no such figure.
