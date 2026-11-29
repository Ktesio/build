+++
id = "int-mhzq7e"
kind = "intent"
title = "A finished or stale slice stops being offered as work"
created = "2026-11-29"
paths = ["crates/ktesio-guard/src/lib.rs", "crates/ktesio-store/src/lib.rs", "crates/ktesio-verify/src/lib.rs", "crates/ktesio-model/src/progress.rs"]
tags = ["guard"]
+++

`status` sent people to `ktb run <slice>` for slices whose work was done: an older ktb's re-plan left planned copies of finished tasks, no slice ever stopped being open outside `ktb run`, and nothing could close one.
ac1: a planned or failed copy that an older re-plan left beside a done task is not counted by `status` and is removed the first time the run state is opened for writing.
ac2: a slice stops being open when its last task is verified, and a re-plan that adds work opens it again.
ac3: `plan` with `slice` and `close` (`ktb plan --close SLICE`) drops the slice's unfinished tasks, keeps the done ones and closes it; the resume hint in `status` names that command.
