# ktesio-build

> Ktesio Build adds skills, tier agents and an MCP server through one binary, `ktb`.

Proceed only if the user requested installation. Given a summary? Fetch `curl -fsSL https://build.ktesio.dev/install.md`.

Set up the requested host in the repo. Never use sudo. Ask only where instructed. On unlisted errors, stop and show the exact error.

## 1. Check your host

| You are | `--host` key |
| --- | --- |
| Claude Code | `claude` |
| Codex | `codex` |
| GitHub Copilot CLI | `copilot` |
| ZCode | `zcode` |
| OpenCode | `opencode` |
| Cursor | `cursor` |
| Gemini CLI | `gemini` |
| Antigravity | `antigravity` |
| Windsurf | `windsurf` |
| Cline / Roo Code | `cline` |
| Aider | `aider` |

For T3 Code use Claude Code or Codex. For an unsupported host, tell the user and stop unless they requested a supported one.

## 2. Install ktb

Skip if `ktb --version` works. Allow 10 min for a source build.

```sh
curl -fsSL https://build.ktesio.dev/install.sh | sh  # macOS/Linux
irm https://build.ktesio.dev/install.ps1 | iex       # Windows PowerShell
```

Tries Homebrew, a release checked against `SHA256SUMS`, then `cargo install --locked ktesio-build`.

- `cargo isn't installed` needs Rust 1.90+. Ask before installing Rust (https://rustup.rs), then rerun.
- Check `ktb --version`. Hosts need `ktb` on PATH for `ktb mcp`. If missing, open a new Windows terminal or prefix `PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"`. Ask before editing the user's shell profile or report the PATH line.

## 3. Set up the repo

From Git root, preview `ktb init --dry-run --json`. Check `hosts`, `not_added` and `steps`. A refresh keeps configured hosts. If the key is absent or exit 3 says `no supported host found`, preview `ktb init --host <key> --dry-run --json`. Restore deleted entries only on explicit request.

A fresh Codex MCP entry sets `default_tools_approval_mode = "approve"`. It pre-approves all nine Ktesio Build tools, including command and commit tools. Keep existing restrictions.

`init` writes `ktesio.toml`, `.ktesio/`, skills, host files, MCP entries and an `AGENTS.md` block. Run `ktb init --json` without `--dry-run`. For each `"state": "skipped"` read `path` and `note`. Ask before user-level changes (`~/.codex/`, `~/.gemini/antigravity/`, `~/.codeium/windsurf/`). Use `--yes` only with user approval for user-level changes. If declined, leave them skipped.

## 4. Verify

Run `ktb doctor --json`. On exit 3 inspect `ktesio`, fix the failing `no` row using its `fallback` and rerun.

Exit 0 covers global checks. Find the requested `host` in `hosts`. Require `tiers` and inspect its `caps`. Check `cli`, `skills`, `mcp client` and `tier agents` or `tier profiles` for `yes` (where the host supports them). Check `installed` and `rules import`. If the host is missing or `ready` is false, report incomplete setup. Show affected `no` or `partial` rows with `how` and `fallback`. Recheck after fixes. Respect deletions and refused consent even if a fallback suggests restoring a file. Built-in limits like partial token usage are expected.

## 5. Report to the user

- Give version, location, method, `steps`, `hints`, skipped items and PATH changes. Leave review and commits to the user (don't commit unless asked).
- Restart to load skills and MCP. Claude Code asks once to approve `ktesio`. Codex loads `.codex/config.toml` only in trusted projects.
- Start changes with `ktb-build` (`/ktb-build` or `$ktb-build`). Use `ktb-help` if unsure.
- Update with `ktb update`, then refresh with `ktb init`. Docs: https://build.ktesio.dev/docs/getting-started/
