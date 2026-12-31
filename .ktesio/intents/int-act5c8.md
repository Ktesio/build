+++
id = "int-act5c8"
kind = "intent"
title = "Keep controlled work tied to its acceptance outcome"
created = "2026-12-31"
paths = ["crates/ktesio-cli/src/workflow.rs"]
+++

An operator needs to see progress, likely cost and risks before authorizing another action. Repeated work must not silently count as acceptance.
Out of scope: live deployments, paid trials, removing project checks or granting recovery without approval.
ac1: Show elapsed time and explicit outcome evidence. Detect repeated misses, prerequisite chains and budget stalls before discretionary dispatch. Keep cleanup available.
ac2: Estimate verification from actual samples, expose capacity and account for overlapping costs without treating missing cost as zero.
ac3: Reuse only valid successful checks, classify failures and preserve stopped attempts and final safety checks.
ac4: Live deployment requires revision-bound readiness, valid authority, sufficient time, diagnostic coverage and cleanup.
ac5: Replay an offline synthetic workload with the real CLI and record comparative metrics and limits.
