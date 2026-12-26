+++
id = "int-95fz9b"
kind = "intent"
title = "Release Ktesio Build 0.0.40 and document the upgrade from 0.0.39"
created = "2026-12-26"
paths = ["Cargo.toml", "CHANGELOG.md", "docs/config.toml"]
tags = ["release"]
+++

People upgrading need matching package versions, current host and command examples, and instructions to refresh the local index and agent sessions.

ac1: The workspace, lockfile, installed stamp and site use 0.0.40. Release tests pass.
ac2: Release notes cover PRs #423 through #431. The README and guides reflect the shipped commands and upgrade steps. The site builds and passes its checks.
