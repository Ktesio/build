+++
id = "dec-m3bbm1"
kind = "decision"
title = "Evaluate gh with a local release bundle and independently trusted roots"
created = "2026-12-19"
links = ["implements:int-6ety37", "depends_on:dec-9e3jq8"]
paths = ["scripts/test-provenance.py", "scripts/fixtures/provenance", "docs/content/docs/development.md"]
tags = ["release"]
+++

Use the existing GitHub attestation over SHA256SUMS and the archives. The v0.0.36 offline test checks the repository, release workflow, exact source ref and commit, then matches every signed subject against the manifest. Repository scope alone accepted the wrong workflow, ref and commit expectations.

For possible enforcement, publish the pinned action’s bundle-path output alongside each release. Supply reviewed roots independently and require a trusted release-to-commit mapping. Fail closed before extraction on any missing or invalid input. This avoids a login and online lookup at verification time but requires a compatible external gh. Keep int-9fskdp open pending explicit user approval of that prerequisite. No change to publishing or installation here.
