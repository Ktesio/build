+++
id = "dec-ssm22x"
kind = "decision"
title = "Keep execution authority with an isolated operator"
created = "2026-12-26"
links = ["implements:int-bz39sc"]
paths = ["crates/ktesio-cli/src/workflow.rs"]
tags = ["guard"]
subject = "controlled-execution"
+++

A project choosing a work item destination, including none, enables controlled execution. Keep the runner, grants and privileged tools outside the writable checkout. Scope each single-use approval to the task, revision, tracker state, limits and target. Require explicit deployment assessment at merge and publication. A host without isolation can plan and review only. Preserve existing CLI behavior for projects that have never selected a destination.
