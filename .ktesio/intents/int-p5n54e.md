+++
id = "int-p5n54e"
kind = "intent"
title = "Cleanup takes OpenCode's BMAD commands and a comments-only custom folder"
created = "2026-11-29"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
+++

`ktb import --cleanup` left OpenCode's BMAD commands (`.opencode/commands/bmad-*.md`, pointing at removed skills) and a `_bmad/custom/` holding only BMAD's commented template, and its `references` could not tell a comment from a real use.
ac1: `.opencode/commands/bmad-*` files are scaffolding; the repo's other commands there are not.
ac2: a `_bmad/custom/` whose files are only `.gitignore` and `.toml` files of comments and blank lines is scaffolding; one with a real override is still kept.
ac3: a `references` entry lists in `comments` the files that name the path only on comment lines.
