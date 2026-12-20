+++
id = "int-d5tzpn"
kind = "intent"
title = "Keep relevant records near the top as the project grows"
created = "2026-12-19"
paths = ["crates/ktesio-context/src/lib.rs", "crates/ktesio-store/src/lib.rs"]
+++

New records can displace an existing decision for an unchanged question. Test general ranking signals against the original pin and later snapshots, including queries outside the development set.

Out of scope: altering unrelated commands, adding dependencies or reducing existing safeguards.

ac1: Recover at least 32 first hits and 46 top-five hits on the frozen 0.0.37 record queries. Check both versions and the current checkout. Do not select by record ID, benchmark question, date or repository.
ac2: Preserve the pinned 36 first and 49 top-five record hits. Report file retrieval and independent holdouts with the model on and off, including any individual losses.
ac3: Test the chosen ranking rule and document its limits. Preserve explicit lookups, controls and tier limits. Add no new network calls or dependencies.
