+++
id = "int-jy02n1"
kind = "intent"
title = "Report missing test references before running verification"
created = "2026-12-30"
paths = ["crates/ktesio-verify/src/lib.rs"]
+++

Check required citations after the assigned check, before repository checks, and again after controls. List relevant test paths and preserve attempt history. See #443.

Out of scope: bypassing verification, changing tracker settings or granting execution.

ac1: A moved test with stale references stops before an expensive check. A generating task check and a fully cited test still reach repository checks and final citation validation.
