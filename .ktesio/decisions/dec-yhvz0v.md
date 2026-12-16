+++
id = "dec-yhvz0v"
kind = "decision"
title = "Files under .ktesio are written whole, and never through a link out of the repo"
created = "2026-12-16"
links = ["implements:int-t3qgk5", "depends_on:dec-fr4vwz"]
paths = ["crates/ktesio-model/src/record.rs", "crates/ktesio-guard/src/team.rs", "crates/ktesio-verify/src/confirm.rs", "crates/ktesio-hosts/src/install.rs"]
tags = ["storage"]
+++

A clone can commit a link, so `.ktesio/intents`, `.ktesio/learned` or a file in the cache could name a folder or file of the user's. Reads refused such links (int-1f33gv), writes followed them. Now everything ktb writes under `.ktesio` goes through `write_in_repo(root, rel, bytes)`: records, restatements and moves, `share`, `check --confirm`, import, the cache's small files (`synced`, `index.db.vetted`, `scan`, `moved`) and failure logs. It refuses, with exit 3 and the link named, when a part of the path is a link that resolves outside the repo or to nothing; else it makes the folder and calls `write_atomic`, so the file is the old one or the new one. `link_out` is the one test, and `init` uses it too.

- A link that stays in the repo works, `.ktesio` itself included, and so does a repo reached through a link (macOS `/tmp`): both sides are resolved before they are compared. Only a path part that is a link is resolved, so the usual write costs one `lstat` a part.
- The cache's small files are best effort: when refused they are not written, and the command still answers, slower.
- `ktb import --cleanup` makes the check before it removes anything, as a block in an `AGENTS.md` outside the repo can't be cut out.
- The failure logs folder is checked before its old files are dropped: through a link, that deleted week-old files of the user's.

Not chosen: refusing every link under `.ktesio` (a repo that keeps its records in another of its folders would stop working); replacing the link with a real folder (it would hide the records the person had there). A link swapped in between the check and the write is not covered: whoever can do that can already write to the repo.
