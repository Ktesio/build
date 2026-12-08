+++
id = "dec-et9cxy"
kind = "decision"
title = "An unknown ktesio.toml field gets a hedged update hint when a newer ktb set the repo up"
created = "2026-12-07"
links = ["touches:dec-24wx6z"]
paths = ["crates/ktesio-model/src/config.rs"]
tags = ["config", "copy"]
subject = "older-ktb-hint"
+++

When ktesio.toml fails on `unknown field` and `.ktesio/installed` names a newer ktb, the error keeps toml's message verbatim (its `expected one of ...` list included) and appends a hedged hint: this ktb may be older than ktb B, which last set the repo up; run `ktb update` (or move the mise pin), then restart the session so its MCP server starts the new ktb.

- The stamp names the newest ktb that wrote or checked the repo's files. It signals that a newer ktb exists, not that this field comes from it, so the hint says "may be older" and a real typo stays diagnosable from toml's list.
- The stamp is read only after a failed parse, through `stamp_newer` (moved to ktesio-model, re-exported by ktesio-hosts): no extra IO on a successful load. A missing, junk, equal, older, over-64-byte or non-UTF-8 stamp gives the bare error.
- `unknown variant` and `invalid type` errors stay bare for now.

Builds on dec-24wx6z (deny_unknown_fields).
