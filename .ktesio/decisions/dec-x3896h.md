+++
id = "dec-x3896h"
kind = "decision"
title = "Link the new workflow tests once and leave the verification pilot intact"
created = "2026-12-20"
links = ["implements:int-2q67b2", "depends_on:dec-3fyqb3"]
paths = ["crates/ktesio-cli/tests/workflow.rs", "crates/ktesio-cli/tests/support/verify_repo.rs"]
tags = ["test"]
subject = "workflow-fixtures"
+++

Keep the six original verification targets in dec-3fyqb3 as they are. Six new CLI targets share the same Git fixture and have no reason to link it six more times. Compile these new tests as separate modules of one workflow target. Preserve per-test temporary directories and Git setup.

Measured the same 30 cases on macOS arm64 with Rust 1.100.1, the existing dependency artifacts, test mode and no debug information. Rebuild the six executables or the one combined executable six times each, alternating which goes first. Count user and system CPU time for the compiler and its children. The median fell from 2.026 s to 0.704 s. Combined binary size fell from 13,335,568 bytes to 5,284,272 bytes. These figures cover only these test executables with warm dependencies. Three runs of the grouped tests passed, as did the six unchanged verification targets.
