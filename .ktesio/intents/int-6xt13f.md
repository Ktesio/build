+++
id = "int-6xt13f"
kind = "intent"
title = "Publish Ktesio Build 0.0.39 with clear copy review reasons and recall diagnostics"
created = "2026-12-22"
paths = ["Cargo.toml", "CHANGELOG.md", "docs/config.toml"]
tags = ["release"]
+++

People upgrading from 0.0.38 need matching packages and examples, release notes explaining what triggered UX and copy review, and a way to distinguish retrieval experiments from production changes.

Out of scope: changing ranking defaults, historical results or updater dependencies.

ac1: All workspace packages, locked internal dependencies, installed stamp and site agree on 0.0.39 and the release tests pass.
ac2: Release notes cover the five merged changes and upgrade steps. The installation examples use 0.0.39 and the docs build and pass site checks.
