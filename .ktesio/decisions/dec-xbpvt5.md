+++
id = "dec-xbpvt5"
kind = "decision"
title = "First-class support for Cursor, Gemini CLI, Antigravity, Windsurf, Cline/Roo Code, and Aider"
created = "2026-12-26"
links = ["implements:int-30qh9z"]
paths = ["crates/ktesio-hosts/src/lib.rs", "crates/ktesio-hosts/src/detect.rs", "crates/ktesio-hosts/src/caps.rs", "crates/ktesio-hosts/src/install.rs", "crates/ktesio-hosts/src/exec.rs", "crates/ktesio-cli/src/doctor.rs", "crates/ktesio-cli/src/runner.rs"]
tags = ["hosts"]
+++

Extends Host::ALL to 11 hosts by adding Cursor, Gemini CLI, Antigravity, Windsurf, Cline / Roo Code, and Aider.

Editor/IDE hosts (Cursor, Antigravity, Windsurf, Cline) set Host::has_cli() = false so neither detect nor doctor ever searches PATH for or spawns GUI binaries. Repo-local rules files (.cursor/rules/ktesio.mdc, GEMINI.md -> @AGENTS.md, .agent/rules/ktesio.md, .windsurf/rules/ktesio.md, .clinerules/ktesio.md, and .aider.conf.yml read: AGENTS.md) preserve existing user edits and settings. User-level MCP configs for Antigravity (~/.gemini/antigravity/mcp_config.json) and Windsurf (~/.codeium/windsurf/mcp_config.json) are marked user: true and gated behind --yes or explicit interactive confirmation.

ktb doctor gates readiness on MCP only for hosts whose static capability table marks mcp client = yes (so Aider reports mcp client = no with CLI twins fallback while still reaching ready = true). ktb run adds built-in headless adapters for Gemini CLI (gemini -p --output-format stream-json --approval-mode yolo) and Aider (aider --message --yes-always --no-auto-commits --no-stream), while IDE hosts without a headless CLI use [run] cmd.
