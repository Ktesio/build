+++
id = "dec-6sjths"
kind = "decision"
title = "verify fails a planned task that changed nothing and never commits tool droppings"
created = "2026-11-26"
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
subject = "verify-no-change"
+++

A planned task whose only changes are under .ktesio/ fails with "no changes in the working tree"; otherwise a no-op attempt passed whenever the old tests passed. __pycache__, *.pyc, .pytest_cache, node_modules and .DS_Store never count as changes and are excluded from the commit. Also fixed: changed_files listed every tracked file when the tree was clean (its no-HEAD fallback ran whenever nothing changed).
