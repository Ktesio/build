+++
id = "int-pe56xj"
kind = "intent"
title = "An init for some hosts stamps the repo when the hosts left out are current"
created = "2026-11-30"
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-cli/src/init.rs"]
tags = ["init"]
+++

heronis.run lists claude, codex, copilot and zcode in `ktesio.toml` but runs `ktb init --host claude,copilot,zcode`, since a commit deleted `.codex/config.toml`. That init refreshed every file Codex reads, yet `.ktesio/installed` kept `0.0.8` because only an init over every listed host wrote it.

ac1: An `init --host` that leaves out some of `ktesio.toml`'s hosts writes the stamp as an init over all of them would, when the hosts left out have nothing to change (a `.codex/config.toml` deleted in a commit counts as nothing).
ac2: When a host left out has files to change, the stamp stays and its step in the reply names that host and `ktb init --host <host>`.
ac3: A stamp from a newer ktb still stops init, and a newer version with the same hash stays.
