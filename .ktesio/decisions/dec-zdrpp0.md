+++
id = "dec-zdrpp0"
kind = "decision"
title = "OpenCode support writes the V2 config under .opencode/ only"
created = "2026-12-07"
links = ["implements:int-qgbqyf"]
paths = ["crates/ktesio-hosts/src/install.rs", "crates/ktesio-hosts/src/detect.rs"]
tags = ["hosts", "public-api"]
subject = "opencode-config"
+++

OpenCode support writes OpenCode's V2 config format only: the MCP server under `mcp.servers.ktesio` in `.opencode/opencode.json` (merged, never replacing other keys), tier agents as `.opencode/agents/ktb-*.md` with V2 frontmatter (`description`, `mode: subagent`, optional `model: provider/model#variant`), and skills read from `.agents/skills` without a copy. Everything ktb writes for OpenCode sits under `.opencode/`, so the repo root gains no file. The global config folder is `$XDG_CONFIG_HOME/opencode`, else `~/.config/opencode` (OpenCode documents no variable of its own). Doctor reports an OpenCode below 2 as `partial`.

Why: Islam chose V2 only (2026-12-07). V2 is what OpenCode documents; keeping one shape keeps the installer and its tests small. A `.opencode/` config file outranks the root one in OpenCode's merge order, so ktb's server entry wins without touching the user's root `opencode.json`.

Not chosen: writing V1 and V2 by detected version (more code to keep current); the root `opencode.json` (adds a file at the repo root).
