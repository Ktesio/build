+++
id = "dec-m9kcqx"
kind = "decision"
title = "install.md on build.ktesio.dev: the install guide agents fetch and follow"
created = "2026-11-28"
links = ["depends_on:dec-rn4tt0", "depends_on:dec-k9jye2"]
paths = ["docs/static/install.md", "docs/static/_redirects", "docs/static/_headers"]
tags = ["docs", "release"]
subject = "install-guide"
+++

`https://build.ktesio.dev/install.md` is a static file of the docs site (`docs/static/install.md`), so a user can tell any coding agent "install Ktesio Build from https://build.ktesio.dev/install.md". It says what Ktesio Build is, then walks the agent through five steps: check the host, run the install script for the OS, `ktb init`, `ktb doctor`, report to the user.

It follows the install.md convention (H1 slug, summary blockquote, OBJECTIVE, DONE WHEN, numbered steps, EXECUTE NOW) with two deliberate differences. It speaks about the user, not as the user ("I want you to..."), because an agent should take its authority from what its user asked, not from a fetched file. And it is not fully autonomous: the agent asks before installing Rust, editing a shell profile or writing user-level files (`ktb init --yes`), and never uses sudo or commits.

The guide does not pick the install method itself. It runs install.sh or install.ps1, which already choose brew, binary or cargo, so the two can't disagree and the guide stays true when releases become downloadable. Done means `ktb doctor` exits 0, which is the same test doctor applies (config, on PATH, mcp server).

Hosts come from `Host::ALL`. A host that `init` doesn't take is told to stop and tell the user, not to improvise a setup. `crates/ktesio-cli/tests/budgets.rs` fails when the guide lacks a row for a host or reaches 1,200 estimated tokens, the skill budget: an agent reads all of it.

Served as `text/markdown` at `/install.md`. `/install.txt` serves the same file through a 200 rewrite in `docs/static/_redirects`, for tools and habits that expect .txt; there is one source file.
