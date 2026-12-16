+++
id = "dec-p2xczd"
kind = "decision"
title = "A git read that hangs is stopped after 45 s with exit 3"
created = "2026-12-16"
links = ["implements:int-t08761", "depends_on:dec-5tka2h"]
paths = ["crates/ktesio-model/src/git.rs"]
tags = ["git", "perf"]
+++

A git read stops after 45 s (`KTESIO_GIT_TIMEOUT_S`; a value that is not seconds above 0 is named in the error), and the command exits 3 naming `core.fsmonitor` and network mounts. An MCP server answers one call at a time, so a hung read used to cost the session. 45 s leaves a slow `git status` of a huge checkout alone and still answers before the 60 s Codex gives a tool call. It is an environment variable, not a `ktesio.toml` key: it fits a machine, not a repo, and git is read before the config.

`status` and `sync` fail on a hang, though they answer when git refuses: the next read would hang as long. Writes (`revert`, `stash`) have no limit, as half of one is worse than a wait; the commit has its own (`[verify] commit_timeout_s`).

The limit is on git, not on its stderr, which a process its hook left behind may hold open. Git stays in ktb's process group, so what ends that group (Ctrl-C, a host that cancels) ends it and its hook. At the limit ktb lists the processes under git (`/proc`, else `ps`) and sends them SIGTERM, on which git removes its `index.lock`, and SIGKILL within 2 s. A `git status` killed outright has its lock removed, when the lock is as new as the read. Not chosen: a process group per read, which outlived a ktb that was killed, with no limit left.

Two threads per read do the waiting, as a dead mount can keep a killed git from ever being reaped.
