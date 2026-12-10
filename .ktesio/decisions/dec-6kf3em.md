+++
id = "dec-6kf3em"
kind = "decision"
title = "A cut subject closes what it opens, and a follow-up says the goal is the done one's"
created = "2026-12-10"
links = ["implements:int-jvm7xw", "depends_on:dec-3b1bjt"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
subject = "commit-subject"
+++

Builds on dec-3b1bjt. A cut that would end inside a backtick span, bracket or double quote ends before it; when that leaves under a quarter of the room, the mark that opened it goes instead. Still no ellipsis. A follow-up names its files only when one or two changed: one name of 34 says nothing of the rest. Its body opens with `Follow-up to <id>, which was done before this commit.`, then round 1's goal, which says nothing of the fix. A follow-up of records alone is `Record a decision: <title>` (`docs(records): <title>` with Conventional Commits) and lists each record's id and title, without the goal. Not chosen: a planner-given title, a schema field the budget lacks, while `--message` already names a follow-up's own change; requiring `--message` on a follow-up, since slice reviews land their fixes without one. Why: heronis.run's subject ended in an open backtick span, and its follow-ups repeated round 1's goal (#249).
