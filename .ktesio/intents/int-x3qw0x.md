+++
id = "int-x3qw0x"
kind = "intent"
title = "A rejected assumption's decision says it does not hold"
created = "2026-12-11"
paths = ["crates/ktesio-verify/src/digest.rs"]
tags = ["verify"]
+++

Issue #264: `ktb reject` wrote a decision whose body was the note followed by the assumption's own text, so the decision restated what was ruled out as if it held, and a pack or a reader got the opposite of the ruling.

ac1: the decision `ktb reject ASM` writes opens with a line naming ASM by id and saying it does not hold.
ac2: a `--note` follows as `Instead: <note>`; the assumption's text appears only quoted (`> ` lines) under a line that says it was ruled out.
ac3: with no note there is no `Instead:` line, and no line outside the quote restates the assumption.
ac4: `ktb accept` writes the note and the assumption's text as before.
ac5: a long assumption text is cut with a `> …` line so the decision stays under the record body cap and is written.
