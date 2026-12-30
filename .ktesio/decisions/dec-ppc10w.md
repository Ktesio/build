+++
id = "dec-ppc10w"
kind = "decision"
title = "Explain which questions block a workflow task"
created = "2026-12-30"
links = ["implements:int-xm6pp5"]
paths = ["crates/ktesio-cli/src/workflow.rs"]
subject = "workflow-questions"
+++

Show record questions separately from the plan card. Retain global questions and explicit intent links. Include path matches from task scope, staged files and working changes. Only applicable records block execution. Report the scope that matched.
