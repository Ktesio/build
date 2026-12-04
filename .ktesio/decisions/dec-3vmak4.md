+++
id = "dec-3vmak4"
kind = "decision"
title = "An intent's status tag is read through the flags of the repo's statuses; built work stays computed"
created = "2026-12-04"
links = ["depends_on:dec-hyny2d", "depends_on:dec-n8bmb7", "implements:int-qn0s8w"]
supersedes = ["dec-wtabcd", "asm-62gpa1"]
paths = ["crates/ktesio-model/src/progress.rs", "crates/ktesio-model/src/scan.rs", "crates/ktesio-model/src/status.rs", "crates/ktesio-cli/src/import.rs", "crates/ktesio-cli/src/restate.rs"]
tags = ["status", "migrate"]
subject = "progress"
+++

An intent's state comes from committed data and its one `status-<name>` tag (`[a-z0-9-]`), read through the flags of the repo's statuses: `[[status]]` in ktesio.toml, else the built-in open, in-progress (`active`), on-hold (`next = false`) and done (`done`). `done` is finished: never next, its dependents may start, counted done. `active` is doing: next resumes it first. `next = false` is held: never next, nor what waits on it, and a goal run stops at it. A tag that names no defined status is not read.

As before (dec-wtabcd): progress is derived from acN lines, tests citing `<intent-id>#acN`, `Ktesio-Intent:` and `Ktesio-Checks:` trailers and the tag, never local state. A restated intent is the same intent while its body is unchanged but for its status lines, so citations and trailers of the old id count, and a `depends_on` link to a superseded intent follows to its successor. Holding a goal does not hold its parts. Import writes the tags from the tracker (hold, blocked, paused and parked as `status-on-hold`; a dropped document as `status-dropped`, superseded by its decision), and a file's own status still wins over sprint-status.yaml. A tag steers unattended goal runs too and is trusted like any record a reviewer merged.

The built rule stays computed: every check cited and every dependency finished; with no checks, a commit, or for a goal its parts. A built intent is never offered by next, unblocks its dependents and is passed by goal runs, whatever its tag. Reporting follows the tag: `status` counts each status and how many in it are built.

Why: teams track more steps than four (#203: Backlog to Ready for Dev to Review, Merged, Deployed, Done verified live), and a tracker mirroring ktb had to work out the rest from GitHub. The tag is a claim, not proof, so evidence still counts. Revisit if tags in done statuses start to hide unbuilt work: `check` could compare them with the citations.

Not chosen: mapping each status onto one of the four states (flags say what a status does to next without a second word list); a `held` flag (the same as `next = false`); ignoring evidence for tagged intents (goal runs would rebuild built work or stall); a state field in the record format, counting done tags on imported records only, or a separate record that holds an intent (as dec-wtabcd said, the tag already carries it).
