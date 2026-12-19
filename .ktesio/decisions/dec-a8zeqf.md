+++
id = "dec-a8zeqf"
kind = "decision"
title = "Document Codex approval against the full Ktesio Build tool registry"
created = "2026-12-19"
links = ["implements:int-ezxz0x", "depends_on:dec-h1f0kh"]
paths = ["crates/ktesio-cli/tests/codex_approval.rs", "docs/content/docs/hosts.md", "README.md"]
+++

Keep the server default from dec-h1f0kh for new project entries. Headless Codex can refuse a call that needs a prompt. The same default applies in interactive sessions. The earlier rationale understated the scope. A tool can do more than read or write records. For example, verify can run check commands and commit, and digest can revert commits when rejecting an assumption.

Test the installed server entry without filters and check the approval guide against the registry used by tools/list. A newly registered tool inherits approval, so its effects need documenting too. Show how to restrict whole tools on the project server, since the same name covers reporting and writing. Keep user-wide policy and other servers out of the change.
