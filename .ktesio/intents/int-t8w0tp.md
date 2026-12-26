+++
id = "int-t8w0tp"
kind = "intent"
title = "Release Ktesio Build 0.0.41 with workflow recovery"
created = "2026-12-26"
paths = ["Cargo.toml", "CHANGELOG.md", "docs/config.toml"]
tags = ["release"]
ref = "#436"
+++

People upgrading from 0.0.40 need a consistent binary, package versions and guidance for the new workflow controls, tracker choice and verification receipts.
Out of scope: new functionality or deployments outside the regular release pipeline.
ac1: The workspace, lockfile, installed stamp and site use 0.0.41. The release parser and release tests pass.
ac2: Release notes cover #434 and #438 and explain how to refresh existing hosts. The documentation builds and passes its site checks.
