+++
id = "int-ezxz0x"
kind = "intent"
title = "Make automatic approval explicit on fresh Codex installs"
created = "2026-12-19"
paths = ["crates/ktesio-cli/tests/codex_approval.rs", "docs/content/docs/hosts.md"]
+++

Keep automatic approval on a new Ktesio Build server. Document which operations this allows, including checks, commits and reverts, and how to restrict access.

ac1: A fresh interactive or headless Codex setup automatically approves every Ktesio Build tool, including mixed read/write tools. Keep dec-h1f0kh and avoid new prompts.
ac2: Test unrelated servers and global settings are unchanged. Explain restrictions and their preservation during refresh.
