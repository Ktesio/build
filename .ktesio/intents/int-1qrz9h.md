+++
id = "int-1qrz9h"
kind = "intent"
title = "Measure correctness and cost for a reduced context candidate without changing defaults"
created = "2026-12-19"
paths = ["scripts/bench-context.py", "scripts/bench-context"]
+++

A lower token estimate alone cannot establish equal task correctness or lower cost. Compare an experimental candidate with the existing pack and a plain host on frozen tasks and report unsuccessful trials too.

ac1: Freeze the three existing fixtures plus a chained feature, a stopped and resumed task and a fresh-checkout decision task with hidden tests. Share goals, snapshots, model, effort, permissions and time caps. Rotate three conditions with three repetitions.
ac2: Order path matches deterministically by existing search rank and shorten weaker matches experimentally. Protect named items and controls. Compare all tiers and frozen holdouts without changing production defaults or weakening floors.
ac3: Report raw outcomes, elapsed time, cost, failures, retries, interventions, tool calls, billed and estimated tokens, unsafe or unrelated changes, and cost per success with zero-success handling. Enforce an aggregate paid budget and stop on missing accounting. Preserve defaults unless correctness, safety, and cost or intervention targets pass.
