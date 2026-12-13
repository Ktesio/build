+++
id = "int-ed2rw5"
kind = "intent"
title = "MCP cache handle and config freshness, run stash and stall probe"
created = "2026-12-13"
paths = ["crates/ktesio-mcp/src/lib.rs", "crates/ktesio-store/src/lib.rs", "crates/ktesio-cli/src/runner.rs", "crates/ktesio-cli/src/goal.rs", "crates/ktesio-hosts/src/exec.rs"]
tags = ["mcp", "resilience"]
+++

A long-lived MCP server keeps state that goes stale while the session runs: an open cache connection to a file that `rm -rf .ktesio/cache` or `git clean -fdx` deleted (WAL mode keeps taking writes into the deleted inode, so slices, tasks, outcomes and spend that cannot be rebuilt are lost), every record parsed again on each call, and a `ktesio.toml` read once per session. A stopped run names its stash by position, and the stall probe's `git status` can take git's lock file. For agents and people who drive Ktesio Build over MCP and `ktb run`.

Out of scope: running MCP verify on a worker thread (its own intent), signal forwarding, and the cache's vetting rules (dec-8d5hnj stays).

ac1: an MCP server whose cache file was deleted, replaced or turned into a symlink since it opened it drops that connection and opens the cache again on the next tool call: plan over MCP, delete `.ktesio/cache`, plan again, and a fresh `Store::open` sees the second slice.
ac2: on unix the MCP server keeps parsed records between calls: two `status` calls parse no record again, and touching one record re-parses only its kind; a kind folder that is a symlink is still parsed again each call.
ac3: the MCP server reads `ktesio.toml` again on every tool call: change `[verify]` between two calls and the second runs the new command.
ac4: a stopped task's stash is reported by its commit sha, not `stash@{0}`: two stops in one run report two distinct shas, and the docs say `git stash apply <sha>`.
ac5: the stall probe runs `git status` without optional locks: git's staging file keeps its mtime across probes.
