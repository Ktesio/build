+++
id = "dec-p2xczd"
kind = "decision"
title = "A git read that hangs is stopped after 45 s with exit 3"
created = "2026-12-16"
links = ["implements:int-t08761", "depends_on:dec-5tka2h"]
paths = ["crates/ktesio-model/src/git.rs"]
tags = ["git", "perf"]
+++

A git read stops after 45 s (`KTESIO_GIT_TIMEOUT_S`), and the command exits 3 naming `core.fsmonitor` and network mounts. An MCP server answers one call at a time, so a hung read used to cost the session. 45 s leaves a slow `git status` of a huge checkout alone and still answers before the 60 s Codex gives a tool call. It is an environment variable, not a `ktesio.toml` key: it fits a machine, not a repo, and git is read before the config.

`status` and `sync` fail on a hang, though they answer when git refuses: the next read would hang as long. Writes (`revert`, `stash`) have no limit, as half of one is worse than a wait; the commit has its own (`[verify] commit_timeout_s`).

A git runs in its own process group with no terminal, so its hooks end with it: SIGTERM, on which git removes its `index.lock`, 2 s, then SIGKILL. At a terminal it shares ktb's group, so Ctrl-C reaches it, and a hook may outlive a stopped git, as with the commit. Only a `git status` killed outright has its lock removed, and only a lock as new as the read.

One thread per read does the waiting, as a dead mount can keep a killed git from ever being reaped. Measured against the release before, 200 runs interleaved on macOS: `status` on 400 records 81 to 88 ms CPU on either side (a loaded machine), within 1 ms of each other; cold start within 0.1 ms. So no shared watchdog was needed.
