+++
id = "int-5vh17v"
kind = "intent"
title = "Let a planner flag a risky task before the first file exists"
created = "2026-12-19"
paths = ["crates/ktesio-guard/src/lib.rs", "crates/ktesio-guard/src/route.rs", "crates/ktesio-mcp/src/lib.rs"]
+++

New paths can lack applicable records, graph data and outcomes. Callers need an explicit way to request conservative routing without creating an unrelated decision.

Out of scope: altering unrelated commands, adding dependencies or reducing existing safeguards.

ac1: On an empty feature directory a caller can explicitly request risk review or triage for an authentication task. Show the reason, require a verdict and retain conservative routing across re-plans.
ac2: Do not route low-risk new files or documentation higher on incidental words alone. Preserve existing scoped risk protections and reject malformed input.
ac3: Support the input through CLI and MCP, explain how to use it and keep schemas inside the existing budget.
