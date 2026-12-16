+++
id = "dec-nqemtp"
kind = "decision"
title = "Every release binary passes one smoke script before upload, and CI runs it on Linux, macOS and Windows"
created = "2026-12-16"
links = ["implements:int-asf52b", "depends_on:dec-mmdsmh", "depends_on:dec-r7m2kq"]
paths = ["scripts/smoke.sh", "scripts/smoke.ps1", ".github/workflows/release.yml", ".github/workflows/ci.yml"]
tags = ["ci", "release"]
+++

CI tests each change on the systems the release ships to, as far as the minutes buy something, and one smoke script runs on every binary before it can be uploaded.

- `scripts/smoke.sh`, and `scripts/smoke.ps1` for Windows, run the main commands of a built `ktb` in a throwaway repo: init, sync, record, recall, plan, pack, a verify that fails, `verify --commit`, status, check, digest, doctor, an MCP call, and a verify that is ended while its check runs. No network, model or host.
- `release.yml` runs it for all five targets between the build and the upload; publishing needs every build. The x86_64 macOS binary is built on the arm runner and runs there through Rosetta.
- `ci.yml` runs the same script on each pull request: on the release build on Linux, on debug builds on macOS and Windows.
- The `macos` job also runs the tests of `ktesio-model` and `ktesio-verify` and the end-to-end fixtures. The other crates' tests stay on Linux.

Why: release binaries only answered `--version` before, and the Intel macOS one did not even do that, so a command broken on one system would have reached its users. Merging the version bump is the release (dec-mmdsmh), so finding the break in the release run is late: it has to fail the pull request.

Two scripts and not one: Windows users have PowerShell, and `sh` there is the one that comes with Git. A test holds both to the same steps.

Not chosen: the whole test suite on macOS and Windows, since many tests use `sh` scripts as stand-ins and would need porting first; bench-e2e.py on Windows, for the same reason; an Intel macOS runner, which would change where dec-r7m2kq builds that binary for one check.
