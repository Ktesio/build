+++
id = "int-9fskdp"
kind = "intent"
title = "Verify release provenance before installing a downloaded ktb binary"
created = "2026-12-19"
links = ["touches:int-6215cs", "depends_on:dec-9e3jq8"]
paths = ["crates/ktesio-cli/src/update.rs"]
tags = ["release", "update"]
+++

Follow-up to #360 for int-6215cs ac12. Existing binary installations check SHA256SUMS but cannot detect a substituted archive accompanied by a substituted checksum file. Keep this requirement open separately from the withdrawn-release rollback work. Decide how to verify GitHub attestations on machines without an authenticated GitHub CLI before changing the updater.

ac1: Before executing or installing a downloaded binary, verify the archive digest and its release provenance for Ktesio/build, the release workflow and the trusted source ref for that release, as described in dec-9e3jq8.
ac2: If proof is missing, invalid, unavailable, for a different file, workflow or ref, or cannot be verified, install nothing. Explain why and leave the installed binary and repo intact.
ac3: Test a valid release and all failure cases without a live network. Document the verifier, its prerequisites and how to recover from a failed check.
