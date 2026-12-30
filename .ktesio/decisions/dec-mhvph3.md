+++
id = "dec-mhvph3"
kind = "decision"
title = "Report missing test references before running verification"
created = "2026-12-30"
links = ["implements:int-jy02n1"]
paths = ["crates/ktesio-verify/src/lib.rs"]
subject = "preflight-refs"
+++

Run the assigned task check before checking citations so it can generate its evidence. If references are missing, report the IDs and changed paths before running repository commands. Keep the final scan after controls, including omitted file checks. Missing evidence still fails the attempt. Parallel repository commands can run together after this boundary.
