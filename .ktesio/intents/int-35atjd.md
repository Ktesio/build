+++
id = "int-35atjd"
kind = "intent"
title = "Stop paying for attempts that can't pass"
created = "2026-11-28"
links = ["depends_on:int-0kt6cz"]
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-verify/src/run.rs", "crates/ktesio-guard/src/lib.rs"]
tags = ["run"]
+++

Goal trials lost paid attempts to doubled check ids, a wrong pytest guess, retries of a missing tool and tests forced on changelog tasks.
ac1: plan stores bare acceptance ids, rejects ids the intent lacks, and verify never doubles the intent.
ac2: pytest is chosen only when the repo configures or imports it.
ac3: a check that fails on a missing tool stops the task instead of retrying.
ac4: a docs or chore task claims its checks with a Ktesio-Checks trailer, and status counts them.
