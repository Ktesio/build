+++
id = "int-4yanya"
kind = "intent"
title = "plan refuses an acceptance id of another intent"
created = "2026-11-29"
links = ["depends_on:int-35atjd"]
paths = ["crates/ktesio-guard/src/lib.rs"]
tags = ["plan"]
+++

A BMAD migration cited `int-acs3tf#ac6` from a task under int-heqpwk. Plan refused it with a message that only listed int-heqpwk's checks. Had int-heqpwk had an `ac6`, the id would have been kept as a bare `ac6`, and the commit would have claimed int-heqpwk#ac6, a check of the wrong intent.
ac1: plan refuses an acceptance id that names another intent, even one whose acN the plan's intent also has, and says to plan under that intent or restate it with `ktb record intent --supersedes ID --state done`.
ac2: an id that names the plan's intent, or an intent it superseded, is stored bare as before.
