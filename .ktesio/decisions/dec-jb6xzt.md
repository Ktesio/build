+++
id = "dec-jb6xzt"
kind = "decision"
title = "plan refuses a recommend that is not one of the call's options"
created = "2026-12-07"
paths = ["crates/ktesio-guard/src/lib.rs"]
tags = ["public-api"]
subject = "recommend-one-options-refused-plan-rather"
+++

`ktb plan` refuses a call whose `recommend` is not empty and not exactly one of its non-empty `options`, instead of the card adding the recommendation as an extra option. The person chose this over matching by prefix (2026-12-07), after a card showed "hold one interval (recommended)" next to "hold one interval (15 min)".

Why: the agent wrote both strings, so it can fix the call in one retry; a fix-up in the card would guess which option was meant and hide the mismatch. A call with a `recommend` and no `options` still renders the recommendation as its one option.
