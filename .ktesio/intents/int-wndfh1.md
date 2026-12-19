+++
id = "int-wndfh1"
kind = "intent"
title = "Require an auditable cost per correct task before recommending smaller packs"
created = "2026-12-19"
links = ["depends_on:int-wrzz1y", "depends_on:int-1qrz9h"]
paths = ["scripts/bench-context.py"]
tags = ["bench"]
+++

Users need to know whether a change lowers the cost of successful work, including failed attempts. A fixed synthetic ledger can verify these decisions without spending.

Out of scope: launching hosts, approving spend, modifying any existing ledger, or changing defaults.

ac1: Test the report against incomplete, synthetic, unaccounted, duplicate and failed attempts. Missing accounting blocks further spending and all savings conclusions. A completed zero-success arm has no cost per success.
ac2: Require a complete matched comparison, include all paid attempts and retries under the aggregate limit, show interventions separately and reject success regressions, lost work and unrelated edits.
ac3: A simulated comparison with shorter inputs alone stays inconclusive. Require equal correctness and lower cost per success or fewer interventions before recommending a change. Keep offline scorer controls separate from evidence of host performance.
