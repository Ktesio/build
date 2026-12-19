+++
id = "int-62p65y"
kind = "intent"
title = "Refuse task context when a rewrite strands the original requirement"
created = "2026-12-19"
paths = ["crates/ktesio-context/src/lib.rs", "crates/ktesio-cli/tests/stranded_pack.rs"]
+++

A rewritten intent can combine an obsolete goal with new acceptance checks.
Out of scope: altering moves or closing a plan.

ac1: Cold and cached CLI and MCP packs refuse rewritten requirements, including opposite or removed checks, with the original and new intent and close/replan guidance.
ac2: A status-only move and an ordinary plan amendment still work. A runner cannot start with a contradictory prompt.
