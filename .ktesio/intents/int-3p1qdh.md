+++
id = "int-3p1qdh"
kind = "intent"
title = "status honours an imported or stated done and on-hold"
created = "2026-11-29"
paths = ["crates/ktesio-model/src/progress.rs", "crates/ktesio-cli/src/import.rs"]
tags = ["status", "migrate"]
+++

After an import every intent was `todo`: the tracker's status sat in a tag (`status-done`) that `status` never read, so `next` pointed at stories that had shipped or were on hold, and `left` counted none done.
ac1: an intent tagged `status-done` is done for `status`: counted in `left.done`, never `next`.
ac2: an intent tagged `status-on-hold` is held: `next` passes over it and over what waits on it, `left` lists it as `held` and counts it, and it is not counted done.
ac3: with only held or done intents left, `next` is not a build and not the "untangle" action; its `why` says how many are on hold.
ac4: import writes `status-on-hold` for a source status of hold, on hold, blocked, paused or parked.
ac5: `ktb record intent --supersedes ID --state open|in-progress|on-hold|done` restates the intent with that status and nothing else changed.
ac6: a goal's `depends_on` link to a part that another intent superseded follows to that intent, so a restated part still counts for its goal.
ac7: an intent tagged `status-in-progress` shows as `doing` and is preferred by `next`.
