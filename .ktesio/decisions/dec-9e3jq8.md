+++
id = "dec-9e3jq8"
kind = "decision"
title = "Release provenance: one GitHub attestation over the archives and SHA256SUMS, no separate signature"
created = "2026-12-05"
links = ["implements:int-khdqdp", "depends_on:dec-r7m2kq", "depends_on:dec-551w2r", "depends_on:dec-rn4tt0"]
supersedes = ["dec-wbb9g0"]
paths = [".github/workflows/release.yml"]
tags = ["release"]
subject = "release-provenance"
+++

The publish job attests build provenance (SLSA, Sigstore keyless through GitHub) for every file it uploads: each `ktb-<tag>-<target>` archive and `SHA256SUMS`, in one `actions/attest-build-provenance` step pinned by commit SHA. It runs only on a real release of a public repository, just before `gh release create`, so a failed attestation publishes nothing; pull requests skip it, as they skip the publish. Only the publish job holds `attestations: write` (with `id-token: write`, which the crates job also holds for trusted publishing). A private repository's release skips the step, since GitHub offers attestations only on public repositories and Enterprise plans.

`gh attestation verify <file> --repo Ktesio/build` alone accepts an attestation from any workflow run in the repository, and a same-repository pull request runs this workflow with these permissions, so someone who can push a branch could mint one by editing the workflow. The docs therefore tell users to add `--signer-workflow Ktesio/build/.github/workflows/release.yml --source-ref refs/heads/main` (`refs/tags/vX.Y.Z` for a hand-pushed tag). Moving the step into its own job would not close that gap, since the edited workflow can drop the gate too, and it would change the release's jobs.

`SHA256SUMS` gets no second signature (cosign keyless, minisign or GPG). Its attestation already is a Sigstore signature over its digest, bound to this repository, workflow and commit, and `gh attestation verify SHA256SUMS --repo Ktesio/build` checks it. A second system would mean another tool to trust, pin and document for the same guarantee.

mise's github backend verifies these attestations itself (`github.github_attestations`, on by default). Homebrew pins the archive checksums the same workflow wrote, and `brew --cache ktb` gives the archive to verify by hand. `cargo install` builds from the crates.io source, published by this workflow through trusted publishing, so there is no binary to attest. The install scripts keep checking `SHA256SUMS` only: verifying attestations needs `gh` or a Sigstore client, which a `curl | sh` install cannot assume.
