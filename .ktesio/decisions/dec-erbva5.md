+++
id = "dec-erbva5"
kind = "decision"
title = "A host CLI that refuses ktb's flags is named, and status leads to ktb doctor"
created = "2026-12-16"
links = ["implements:int-7kc2k6", "depends_on:dec-y7ng4d"]
paths = ["crates/ktesio-hosts/src/exec.rs", "crates/ktesio-cli/src/runner.rs", "crates/ktesio-model/src/progress.rs"]
tags = ["run", "hosts"]
+++

A host CLI too old or too new for this ktb exits on a flag it does not know. `ktb run` called that "host unavailable", and `status` said to run the slice again, which failed the same way.

`exec` now reads it from a host failure (dec-y7ng4d) that printed no JSON event and has a stderr line which names a flag and says it is unknown, unexpected, unrecognized, unsupported or has an invalid value. The wordings were taken from Claude Code, Codex, Copilot, OpenCode and ZCode by starting each with a flag it lacks. `stopped` is then `host refused: ...` with that line and `ktb doctor`, which shows the CLI's version. The slice stays open, one `meta` row (`refused_slice`) keeps the reason, and `status` puts `ktb doctor` first for that slice. The next run in the checkout clears the row and finds out anew.

Not chosen: asking each CLI for its version before a run (100 ms or more each time, and no table says which version has which flag), and marking the slice stopped (nobody stopped it). `[run] cmd` is left out: its flags are the user's own.
