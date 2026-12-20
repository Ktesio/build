+++
id = "int-v36zfy"
kind = "intent"
title = "Publish Ktesio Build 0.0.38 with verified progress and decision review"
created = "2026-12-20"
paths = ["Cargo.toml", "CHANGELOG.md", "docs/config.toml"]
tags = ["release"]
+++

People upgrading from 0.0.37 need versioned binaries and guidance on pending checks, goal planning and explicit confirmation of reviewed decisions.

Out of scope: changing pack limits or updater dependencies.

ac1: Workspace packages, locked dependencies, installed stamp and site agree on 0.0.38 and pass release tests.
ac2: Release notes list the changes and upgrade steps. The published documentation sources build and pass site checks.
