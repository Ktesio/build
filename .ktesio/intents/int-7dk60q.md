+++
id = "int-7dk60q"
kind = "intent"
title = "Dry-run rows show the tier bare"
created = "2026-11-29"
paths = ["crates/ktesio-cli/src/runner.rs"]
+++

On a terminal, `ktb run --dry-run` prints each planned tier without the ✗ mark.

- ac1: each `planned` row shows `[<tier>]`, and the screen holds no ✗.
