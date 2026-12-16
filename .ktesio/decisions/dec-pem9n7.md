+++
id = "dec-pem9n7"
kind = "decision"
title = "A [verify] command can name its paths; a change that could reach it always runs it"
created = "2026-12-16"
links = ["implements:int-6215cs", "touches:dec-pzx8yv", "touches:dec-41qs1f"]
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-model/src/config.rs"]
tags = ["verify"]
subject = "verify-command-paths"
+++

`[verify] commands` takes `{ run, paths }` beside plain strings. Such a command runs when a path git lists as changed against HEAD is under one of `paths`; a string always runs. Measured on a field repo's own verifies first: with its suites split by folder, paths would leave out about half of the time its commands take. A repo whose commands each read most of the tree saves under a tenth.

- The whole tree's changes count, not the task's alone, since checks see the whole tree. The old place of a renamed file counts too.
- All commands run when the task changed nothing, when the tree has no cache key (no git, a submodule, an unreadable file), and when `ktesio.toml` is not at the top of the checkout, where git's paths start elsewhere.
- All run too for a file at the top of the repo that is no document, for `.cargo/` and `.config/`, and for a lockfile anywhere. A rule by place needs no list of tools to keep up to date.
- A command left out is named in `flags` and never cached as passed. The task's check, a `[[verify.rules]]` level or a control that asks for it still runs it.
- A path that no file can match is a config error, as it would leave its command out for good. So is one that reads as a glob `path_matches` does not know (`web/**.js`, `*.[jt]s`): it would match only a file of that literal name. `[` with no `*` beside it stays allowed, since `app/[id]` is a real folder.
- `why` names what asked for a command this time. One left out by its paths and run for a control is the control's, so a failure never offers the steps to commit by hand.

An older ktb refuses the file with exit 3 (`invalid type: map, expected a string`), so it never skips or misreads the form. `paths` next to `run`, not a second table, keeps the order of commands in one list.

Not covered: a commit made by hand with no checks is not looked at again. CI runs every command.
