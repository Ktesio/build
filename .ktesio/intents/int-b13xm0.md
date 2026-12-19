+++
id = "int-b13xm0"
kind = "intent"
title = "Preserve explicit MCP permissions and user settings on host refresh"
created = "2026-12-19"
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-cli/tests/refresh_permissions.rs"]
+++

An upgrade must preserve explicit restrictions even when repairing an existing server command.
Out of scope: changing the automatic approval default on fresh Codex installs.

ac1: Codex retains explicit policy, disabled tools, unknown fields, timeouts, comments and other servers across init, repair and update refresh.
ac2: A fresh Codex setup still approves all Ktesio tools. Repeated setup is byte-stable and respects intentional deletion.
ac3: Repairing a JSON host entry preserves unrelated options, other servers and explicit restrictions.
