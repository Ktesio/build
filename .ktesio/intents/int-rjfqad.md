+++
id = "int-rjfqad"
kind = "intent"
title = "Reduce repeated human drift output while preserving machine evidence"
created = "2026-12-19"
paths = ["crates/ktesio-cli/src/main.rs", "crates/ktesio-cli/tests/grouped_findings.rs"]
+++

Repeated stale findings fill the terminal with the same path and remedy. Group the human report by path and remedy. Leave automatic confirmations and schemas out of scope.

ac1: On the fixed snapshot halve the displayed lines, keep full IDs recoverable and preserve redaction and individual confirmations.
ac2: Keep JSON, severity, exit codes, non-stale details, confirmation behavior and dec-pyed2n unchanged. Test mixed and isolated findings.
