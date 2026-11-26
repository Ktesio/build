+++
id = "dec-4sx8xk"
kind = "decision"
title = "Rejecting an assumption reverts code but keeps every record"
created = "2026-11-26"
paths = ["crates/ktesio-verify/src/digest.rs"]
tags = ["verify"]
subject = "rollback"
+++

reject writes a "Rejected: <title>" decision with the reason, superseding the assumption. With --revert it runs git revert --no-commit over the commits built on it, restores .ktesio/ from HEAD and commits once with Ktesio-Rejected and Ktesio-Decision trailers. Their outcomes are marked wasted. Why: the memory of what was tried and why it failed must survive the rollback, or the same mistake is made again.
