+++
id = "dec-jgd3cq"
kind = "decision"
title = "Post-commit run state in one transaction, healed from the task's trailer"
created = "2026-12-13"
links = ["implements:int-7j94kj", "depends_on:dec-dsqac3", "depends_on:dec-c7hxq1"]
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-model/src/branch.rs"]
tags = ["verify"]
+++

After verify's commit lands, the outcome, the task's status, attempts and tier, the assumptions it used and its slice's status go in one `BEGIN IMMEDIATE` transaction on the store's connection: a crash or a failed write keeps all of them or none, and the error goes in `index_error` as dec-dsqac3 has it. The index sync stays outside. Heal rule (Islam, 2026-12-12: yes, from the task's own non-reverted trailer on HEAD): a planned task that is not done, has nothing left to commit and is not a check task with nothing changed is looked up with one `git log` over HEAD for its `Ktesio-Task:` trailer; a revert commit, a "Follow-up to <id>," commit and a commit named by a `Ktesio-Reverted:` trailer or a plain `git revert` ("This reverts commit <sha>.") do not count. When its commit is found the task is marked done from it with nothing run and no attempt counted, its review lenses are worked out from its planned files (the lost reply carried them), and a pass outcome for that sha is added only when none was kept. Why: the writes were separate autocommits, so a crash between them left a landed commit whose task the next verify failed as "work missing", with a host rerun or escalation on top. Not chosen: healing from any commit naming the task (a revert or a follow-up is not its work), or a journal of pending writes. Cost: one extra `git log` on the rare "no changes" path.
