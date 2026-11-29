+++
id = "int-5y8as8"
kind = "intent"
title = "Commit subjects read as whole phrases, and a follow-up says what it fixed"
created = "2026-11-29"
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

verify's commit subjects read badly: a long goal was cut mid-phrase ("... from kb-* to ktb-* for ktb"), and a review fix committed on a done task reused the task's subject with the task's first planned file in brackets, whatever it changed.
ac1: a goal longer than the subject is cut where it still reads as a phrase: at its last clause break when it has one, else at a word, never ending on a word that only leads into what was cut.
ac2: when the subject does not hold the whole goal, the goal opens the commit body, before the trailers.
ac3: a commit on a done task says it is a follow-up fix and names the files it changed.
