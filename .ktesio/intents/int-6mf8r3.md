+++
id = "int-6mf8r3"
kind = "intent"
title = "Release Ktesio Build 0.0.37 with upgrade guidance"
created = "2026-12-19"
links = ["depends_on:dec-36zn8p", "depends_on:dec-mmdsmh", "depends_on:dec-xyz7jk"]
paths = ["Cargo.toml", "CHANGELOG.md", "docs/config.toml"]
tags = ["release"]
+++

People upgrading from 0.0.36 need the stricter verification rules, recovery steps and host refresh instructions alongside the version they install.

Out of scope: new product changes, smaller default packs and automatic updater provenance enforcement.

ac1: The workspace, lockfile, site and installed stamp agree on 0.0.37 and the release tests pass.
ac2: The release notes script prints the 0.0.37 changes and upgrade guidance. Documentation builds and passes site checks.
