+++
id = "dec-8jx1my"
kind = "decision"
title = "Cleanup takes OpenCode's BMAD commands and a template-only custom folder, and marks comment mentions"
created = "2026-11-29"
links = ["depends_on:dec-hyny2d"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
subject = "import-cleanup"
+++

Cleanup counts `.opencode/commands/` among the host folders whose framework entries are scaffolding (`bmad*`, and for SpecKit `speckit*`), next to `.opencode/command/`. `_bmad/custom/` is scaffolding when it holds only `.gitignore` and `.toml` files of comments and blank lines, BMAD's own template; with any real override, or a symlink, it is kept, as before. A `references` entry lists in `comments` the files whose every line naming the path is a comment of their kind (`#` in shell, Python, YAML, TOML and ignore files but not `#!` or `#include`; `//`, `/*`, `*` in C-like code but not `//go:`; `--` in SQL and Lua; `<!--` in Markdown and HTML), and lists them after real uses; any other file's mention is a real use. Why: a migrated repo kept 50 OpenCode commands that pointed at removed skills and a template-only `custom/`, and a `.gitignore` note read like a script that cleanup would break.
