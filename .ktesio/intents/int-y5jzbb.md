+++
id = "int-y5jzbb"
kind = "intent"
title = "Detect accidental Markdown whitespace before saving an immutable record"
created = "2026-12-19"
paths = ["crates/ktesio-model/src/ops.rs"]
+++

An internal trailing space can cause git diff --check to reject a new record after creation. Give the author a chance to correct their input before recording it.

Out of scope: altering unrelated commands, adding dependencies or reducing existing safeguards.

ac1: Flag an internal accidental trailing space or tab with the line number and a clear way to resubmit. Leave no immutable record on refusal. Verify the corrected result passes git diff --check.
ac2: Do not silently remove Markdown hard breaks, change literal code block contents or rewrite previously committed records. Test prose, code, existing records and resubmission.
ac3: Both CLI and MCP use the same preflight for new records. Document the behavior, including significant whitespace.
