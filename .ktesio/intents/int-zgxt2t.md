+++
id = "int-zgxt2t"
kind = "intent"
title = "Verify binary upgrades from releases without a bundled attestation"
created = "2026-12-26"
paths = [".github/workflows/release-check.yml", "docs/content/docs/getting-started.md"]
tags = ["release"]
+++

Clean runners need to install the previous binary before exercising the updater. GitHub CLI requires authentication to retrieve the previous release’s public attestation when the bundle is missing.

ac1: Unix and Windows binary checks can verify the older release on a clean runner with read-only access. The installer continues to reject invalid evidence.
ac2: The installation guide explains when GitHub CLI needs authentication and how to verify a bundled release.
