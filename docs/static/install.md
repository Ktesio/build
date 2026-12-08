# ktesio-build

> Ktesio Build gives AI coding agents project memory, context packs, model routing and verification. It isn't an agent: it adds skills, tier agents and an MCP server to the host you already run. One binary, `ktb`. Apache-2.0.

For a coding agent whose user asked it to install Ktesio Build. If you were given a summary of this file, fetch the exact text first: `curl -fsSL https://build.ktesio.dev/install.md`.

OBJECTIVE: `ktb` is installed, and the user's repo is set up for the host they use.

DONE WHEN: `ktb doctor` exits 0 in the repo root.

Never use sudo. Ask the user only where a step says so. If a step fails in a way this file doesn't cover, stop and show the user the error as printed.

## 1. Check your host

| You are | `--host` key |
| --- | --- |
| Claude Code | `claude` |
| Codex | `codex` |
| GitHub Copilot CLI | `copilot` |
| ZCode | `zcode` |
| OpenCode | `opencode` |

T3 Code runs Claude Code or Codex underneath: use that one's key.

Any other host, such as Cursor or Gemini CLI, isn't supported yet. Tell the user, and go on only if they want the repo set up for a supported host they also use.

## 2. Install ktb

Skip this step if `ktb --version` already works.

```sh
curl -fsSL https://build.ktesio.dev/install.sh | sh    # macOS and Linux
irm https://build.ktesio.dev/install.ps1 | iex         # Windows, in PowerShell
```

The script picks the method for this machine: Homebrew when brew has the formula; else the prebuilt binary from GitHub Releases, checked against `SHA256SUMS`, in `~/.local/bin` (Windows: `%LOCALAPPDATA%\Programs\ktb`, added to the user PATH); else `cargo install --locked ktesio-build` from crates.io.

- Where no prebuilt binary fits, or no release can be downloaded yet, it builds with cargo. That takes a few minutes: give the command a 10-minute timeout.
- If it stops with `cargo isn't installed`, the build needs Rust. Ask the user before installing Rust (https://rustup.rs), then run the script again.

Then run `ktb --version`. If the shell can't find `ktb`, it is in `~/.local/bin` or `~/.cargo/bin` (Windows: open a new terminal). Hosts start the MCP server as `ktb mcp`, so `ktb` must be on PATH:

- For your own commands, prefix them: `PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH" ktb ...`
- The user's shell profile needs that folder too. Ask before you edit it, or put the line in your report.

## 3. Set up the repo

```sh
cd <repo root>    # the folder that holds .git
ktb init
```

`init` detects the hosts on this machine and writes inside the repo: `ktesio.toml`, `.ktesio/`, skills in `.agents/skills/`, each host's agents and MCP entry, and a marked block in `AGENTS.md` (plus an `@AGENTS.md` import in `CLAUDE.md` for Claude Code). Text outside the markers stays as it is, and running `init` again is safe. The reply is JSON.

- Exit 3 with `no supported host found`: run `ktb init --host <key>` with your key from step 1.
- A step with `"state": "skipped"` is a user-level file, such as a Codex tier profile in `~/.codex/`. Ask the user, then run `ktb init --yes`.
- Pass any `hints` on to the user.

## 4. Verify

```sh
ktb doctor
```

Exit 0 means done. Exit 3 means `config`, `on PATH` or `mcp server` under `ktesio` is `no`: fix that row (for `on PATH`, see step 2) and run it again. Rows that are `partial`, and rows for hosts the user doesn't run, are fine: `fallback` says what Ktesio Build does instead.

## 5. Report to the user

In a few lines:

- The version, where `ktb` was installed and by which method.
- The files `init` created, from `steps`. The user reviews and commits them; don't commit unless asked.
- Restart the host session to load the skills and the MCP server. Claude Code asks once to approve the `ktesio` server. Codex loads `.codex/config.toml` only in a trusted project.
- Start any change with the `ktb-build` skill (`/ktb-build <change>` in Claude Code, `$ktb-build <change>` in Codex); `ktb-help` when unsure.
- Anything you skipped, and any PATH line they still need.
- `ktb update` updates `ktb`; then `ktb init` refreshes this repo's skills. Docs: https://build.ktesio.dev/docs/getting-started/

EXECUTE NOW: do steps 1 to 5. Done when `ktb doctor` exits 0 in the repo root.
