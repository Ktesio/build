+++
id = "dec-76secp"
kind = "decision"
title = "Use read-only GitHub attestations access for release upgrade checks"
created = "2026-12-26"
links = ["implements:int-zgxt2t", "depends_on:dec-xyz7jk"]
paths = [".github/workflows/release-check.yml"]
tags = ["ci", "release"]
+++

The v0.0.40 upgrade check stopped before running the updater. Clean runners had GitHub CLI but no login to fetch v0.0.39 attestations. The same binary installed with authenticated verification, then updated to v0.0.40.

Give the binary test steps on Unix and Windows the short-lived workflow token when testing an upgrade. Allow only contents and attestation reads. Keep the existing signature, repository, workflow and source checks in the installers. Test the previous version through the same installer users run, including when its release has no provenance.jsonl.
