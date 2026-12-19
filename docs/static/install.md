# ktesio-build

> Ktesio Build adds project memory, context packs, model routing and verification to your coding host through skills, tier agents and an MCP server. One Apache-2.0 binary, `ktb`.

Only proceed if the user requested installation. Given a summary? Fetch the exact guide with `curl -fsSL https://build.ktesio.dev/install.md`.

OBJECTIVE: Install `ktb` and set up the user's repo for their host.

DONE WHEN: `ktb doctor` exits 0 in the repo root.

Never use sudo. Ask only where instructed. On unlisted errors, stop and show the exact error.

## 1. Check your host

| You are | `--host` key |
| --- | --- |
| Claude Code | `claude` |
| Codex | `codex` |
| GitHub Copilot CLI | `copilot` |
| ZCode | `zcode` |
| OpenCode | `opencode` |

For T3 Code use the underlying Claude Code or Codex key.

Unsupported host? Tell the user and stop unless they request setup for a supported host they also use.

## 2. Install ktb

Skip if `ktb --version` works. Allow 10 minutes for a source build.

```sh
curl -fsSL https://build.ktesio.dev/install.sh | sh  # macOS/Linux
irm https://build.ktesio.dev/install.ps1 | iex       # Windows PowerShell
```

The script tries Homebrew if the formula exists, then a GitHub Releases binary checked against `SHA256SUMS` in `~/.local/bin` (Windows adds `%LOCALAPPDATA%\Programs\ktb` to user PATH). Without a matching download it runs `cargo install --locked ktesio-build` from crates.io.

- `cargo isn't installed` means the build needs Rust 1.90+. Ask before installing Rust (https://rustup.rs), then rerun the script.
- Check `ktb --version`. Hosts need `ktb` on PATH for `ktb mcp`. If missing, open a new Windows terminal or prefix commands with `PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"`. Ask before editing the user's shell profile or report the needed PATH line.

## 3. Set up the repo

```sh
cd <repo root>  # contains .git
ktb init
```

`init` detects hosts and writes `ktesio.toml`, `.ktesio/`, `.agents/skills/`, host agents, MCP entries and a marked `AGENTS.md` block (Claude Code imports `@AGENTS.md` in `CLAUDE.md`). Text outside markers stays intact. Reruns are safe.

For a new Codex MCP entry, `default_tools_approval_mode = "approve"` pre-approves all nine Ktesio Build tools, including tools that run commands and commit changes.

Read the JSON reply.

- Exit 3 with `no supported host found`? Run `ktb init --host <key>` from step 1.
- Review `"state": "skipped"` with the user. For user-level files such as Codex tier profiles in `~/.codex/`, ask first. Only with user approval run `ktb init --yes`.

## 4. Verify

Run `ktb doctor`. Exit 0 means done. On exit 3 fix the `no` row under `ktesio` (`config`, `on PATH` per step 2, or `mcp server`) and rerun. Ignore unused hosts and `partial` rows. See `fallback` for alternatives.

## 5. Report to the user

- Give version, location, method, files from `steps`, `hints`, skipped items and outstanding PATH changes. Leave review and commits to the user (don't commit unless asked).
- Restart the session to load skills and MCP. Claude Code asks once to approve `ktesio`. Codex loads `.codex/config.toml` only in trusted projects.
- Start changes with `ktb-build` (Claude Code `/ktb-build <change>`, Codex `$ktb-build <change>`). Use `ktb-help` if unsure.
- Update with `ktb update`, then refresh repo skills with `ktb init`. See https://build.ktesio.dev/docs/getting-started/

EXECUTE NOW: Follow steps 1–5 until `ktb doctor` exits 0 or a step tells you to stop.
