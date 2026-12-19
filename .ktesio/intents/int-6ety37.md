+++
id = "int-6ety37"
kind = "intent"
title = "Evaluate release provenance verifiers against a signed release offline"
created = "2026-12-19"
paths = ["scripts/test-provenance.py", "scripts/fixtures/provenance"]
+++

A checksum downloaded beside an archive cannot establish its provenance. Evaluate offline conformance and document a viable deployment path while keeping the runtime unchanged.

ac1: Check a real signed release for digest, repository, signer workflow, source ref and commit. Reject missing, malformed, tampered, wrong signer, repo, ref, commit and unavailable proof offline.
ac2: Compare authenticated and signed-out verification, measure binary and trust material sizes and network requirements, and document failure recovery. Preserve dec-9e3jq8. Leave int-9fskdp open until separately approved enforcement.
