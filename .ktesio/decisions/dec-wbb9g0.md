+++
id = "dec-wbb9g0"
kind = "decision"
title = "Release provenance: one GitHub attestation over the archives and SHA256SUMS, no separate signature"
created = "2026-12-03"
links = ["implements:int-khdqdp", "depends_on:dec-551w2r", "depends_on:dec-rn4tt0"]
paths = [".github/workflows/release.yml"]
tags = ["release"]
subject = "release"
+++

The publish job attests build provenance (SLSA, Sigstore keyless through GitHub) for every file it uploads: each `ktb-<tag>-<target>` archive and `SHA256SUMS`, in one `actions/attest-build-provenance` step pinned by commit SHA. It runs only on a real release of a public repository, just before `gh release create`, so a failed attestation publishes nothing; pull requests skip it, as they skip the publish. Only the publish job holds `id-token: write` and `attestations: write`; the other jobs keep `contents: read`.

`SHA256SUMS` gets no second signature (cosign keyless, minisign or GPG). Its attestation already is a Sigstore signature over its digest, bound to this repository, workflow and commit, and `gh attestation verify SHA256SUMS --repo Ktesio/build` checks it. A second system would mean another tool to trust, pin and document for the same guarantee.

mise's github backend verifies these attestations itself (`github.github_attestations`, on by default). Homebrew pins the archive checksums the same workflow wrote, and `brew --cache ktb` gives the archive to verify by hand. `cargo install` builds from the crates.io source, published by this workflow through trusted publishing, so there is no binary to attest. The install scripts keep checking `SHA256SUMS` only: verifying attestations needs `gh` or a Sigstore client, which a `curl | sh` install cannot assume.
