+++
id = "int-y08bmz"
kind = "intent"
title = "Keep pending verification visible in status"
created = "2026-12-20"
paths = ["crates/ktesio-model/src/progress.rs"]
+++

Keep pending verification visible in status (#411).
ac1: Uncommitted citations cannot finish an intent with an open plan or unlock its dependents.
ac2: During a planned verify, status names the task and waits without suggesting a second run.
ac3: A failure stays unfinished and a verified commit counts normally.
