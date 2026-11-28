+++
id = "dec-6957bh"
kind = "decision"
title = "The repo root stops at the git root"
created = "2026-11-28"
paths = ["crates/ktesio-model/src/record.rs"]
tags = ["schema"]
subject = "repo-root"
+++

`Repo::discover` walks up to the nearest `ktesio.toml` but stops at the first folder holding `.git`, so a clone or submodule inside a Ktesio Build repo is its own repo. Why: `ktb init` in a nested clone wrote nothing to the clone and its sessions read the outer repo's rules.
