+++
id = "int-ca1bk4"
kind = "intent"
title = "Show stopped verification and require deliberate recovery"
created = "2026-12-30"
paths = ["crates/ktesio-cli/src/runner.rs"]
+++

Surface stopped verification and the failed check in status and previews. Explain the controlled same-task repair without automatic restart or lost history. See #442.

Out of scope: bypassing verification, changing tracker settings or granting execution.

ac1: A deep task failing different checks retains its stopped outcome and shows how to seek a bounded same-task repair. Preview leaves state unchanged.
