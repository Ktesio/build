+++
id = "dec-24wx6z"
kind = "decision"
title = "Statuses are [[status]] tables in ktesio.toml, checked on load and never written by init"
created = "2026-12-04"
links = ["implements:int-qn0s8w"]
paths = ["crates/ktesio-model/src/config.rs", "crates/ktesio-model/src/status.rs"]
tags = ["status", "release"]
subject = "statuses-config"
+++

Statuses live in `[[status]]` tables of ktesio.toml, in column order: name (`[a-z0-9-]`), label, description, aliases and the flags. A table is checked on load: a bad name, a word two statuses claim, a dropped-record word (`cancelled`, `superseded`) as a name or alias, or a done status that is also active or held makes every command exit 3 and name the status. `init` never writes the table, so a repo without statuses stays readable by older ktb, and with none the built-in four apply: `status` adds its `statuses` block and the per-intent `status`, and `check` its status findings, only when the table exists.

Why: ktesio.toml is where a repo already says how ktb treats it, and the config is `deny_unknown_fields`, so an older ktb refuses the file instead of building held work it cannot read. The docs say to pin the version and update the global install the MCP server runs.

Not chosen: a separate statuses file (a second config to find); a key older ktb would skip (it would read `status-review` as untagged and offer it next).
