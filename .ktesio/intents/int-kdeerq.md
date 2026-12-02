+++
id = "int-kdeerq"
kind = "intent"
title = "verify's trailers join the message's trailer block as git reads it"
created = "2026-12-02"
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

`verify --commit --message` joined its trailers to the message's last paragraph only when every line there was a plain `Key: value`. git reads more as a trailer block (a folded line, `Key:value`, a sign-off beside a non-trailer line, a line of spaces as the paragraph break), so verify opened a second block and git saw only one of the two (#193).

ac1: when git reads the message's last paragraph as trailers, verify's trailers join it after the caller's, and `git interpret-trailers --parse` on the commit lists both, with `ktb digest` still finding the task's commit.
ac2: a last paragraph git reads as prose keeps it: verify's trailers open their own paragraph after it.
ac3: a merge whose prepared message ends in a trailer block gains `Ktesio-Warn` in that block.
