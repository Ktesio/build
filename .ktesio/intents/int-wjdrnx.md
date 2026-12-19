+++
id = "int-wjdrnx"
kind = "intent"
title = "Release Ktesio Build 0.0.36 with current upgrade instructions"
created = "2026-12-19"
links = ["depends_on:dec-36zn8p", "depends_on:dec-mmdsmh"]
paths = ["Cargo.toml", "CHANGELOG.md", "docs/config.toml"]
tags = ["release"]
+++

Users upgrading from 0.0.35 need release notes that cover the changes to verification, indexing, agent runs and updates, with examples matching the binary they will install.

Out of scope: new product changes and automatic release provenance verification.

ac1: The workspace, lockfile, site and installed stamp agree on 0.0.36 and the release tests pass.
ac2: The notes script prints the 0.0.36 changes and upgrade guidance. The documentation builds and passes its site checks.
