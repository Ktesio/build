+++
id = "dec-mz6ajh"
kind = "decision"
title = "init and doctor say when git ignores the records"
created = "2026-12-16"
links = ["implements:int-t3qgk5"]
paths = ["crates/ktesio-cli/src/doctor.rs", "crates/ktesio-cli/src/init.rs"]
tags = ["doctor"]
+++

An ignore rule such as `.ktesio/` or `.*` kept every record out of git while `init`, `doctor` and `verify` reported success: each person's decisions stayed on their machine, and clones and CI saw none. `init` now gives a hint and `doctor` a `records in git` row, shown only then, with the rule, its line and its file. They ask `git check-ignore -v` about a new file of every kind, in one call, so a rule on `*.md` or on one folder counts too. A record that was committed by force does not settle it: the next one would still stay out.

The row is `no`, so doctor exits 3: the repo is not ready to share records. In `.git/info/exclude` the rule is this clone's own and may be meant (trying ktb in a repo without showing it), so the row is `partial` and doctor stays ok.

Not chosen: asking in `record`, `verify` or `status`, which would cost a git call each time for something that is settled once; adding a `!` rule to the person's `.gitignore`.
