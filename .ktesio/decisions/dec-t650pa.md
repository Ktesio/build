+++
id = "dec-t650pa"
kind = "decision"
title = "Refresh only command and args on existing Ktesio stdio entries"
created = "2026-12-19"
links = ["implements:int-b13xm0"]
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-cli/tests/refresh_permissions.rs"]
tags = ["hosts", "init", "update"]
+++

For Codex, Claude Code, Copilot and ZCode, init (including update --init) repairs the command and arguments of an existing ktesio stdio server in place. Keep all other settings, including the absence of an approval mode. Replacing the entry or filling in a deleted setting can undo a restriction during an upgrade.

Only creation of a Codex entry sets default_tools_approval_mode = "approve" for all tools (dec-h1f0kh). A committed deletion of the file still follows dec-cgchap. A URL, incompatible transport, malformed entry or wrongly typed launch field is not a stale command. Stop during planning and name the file so the owner can resolve the conflict without losing configuration.
