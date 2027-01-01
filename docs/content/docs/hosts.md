---
title: "Hosts"
description: "The eleven supported hosts, the files ktb init writes for each, what ktb doctor shows, and what each host can and can't do."
weight: 66
extra:
  group: "reference"
---

Ktesio Build sets up skills, rules, tier agents and MCP connections according to what your host supports. This page lists the hosts it supports, the files `ktb init` writes for each one, and the limits of each host. Read it when you add a host to a repo, or when `ktb doctor` shows a row that isn't `yes`.

## Supported hosts

| Host | `--host` key | Headless CLI that `ktb run` starts |
| --- | --- | --- |
| Claude Code | `claude` | `claude -p` |
| Codex | `codex` | `codex exec` |
| GitHub Copilot CLI | `copilot` | `copilot -p` |
| ZCode | `zcode` | `zcode -p --json` |
| OpenCode | `opencode` | `opencode run --standalone --archived --format json --auto` |
| Cursor | `cursor` | custom `[run] cmd` |
| Gemini CLI | `gemini` | `gemini -p --output-format stream-json --approval-mode yolo` |
| Antigravity | `antigravity` | custom `[run] cmd` |
| Windsurf | `windsurf` | custom `[run] cmd` |
| Cline / Roo Code | `cline` | custom `[run] cmd` |
| Aider | `aider` | `aider --message ... --yes-always --no-auto-commits --no-stream` |

T3 Code drives Claude Code or Codex underneath, so a repo set up for either works in T3 Code as is. Use that host's key.

### How init picks hosts

`ktb init` with no `--host` is `--host auto`. In a repo already set up, it covers the hosts in `ktesio.toml` (its `[tiers.<host>]` tables), so running it after an upgrade keeps the repo's hosts. A host detected there since is named in a hint with the command that adds it, for example `ktb init --host claude,codex,opencode`. In a repo with no hosts yet, it covers every host it detects. A host is detected by any of these signals, and no process is started to find them:

| Signal | Claude Code | Codex | Copilot CLI | ZCode | OpenCode |
| --- | --- | --- | --- | --- | --- |
| `init` runs inside the host | `CLAUDECODE` or `CLAUDE_CODE_ENTRYPOINT` is set | a Codex session variable such as `CODEX_THREAD_ID` or `CODEX_SANDBOX` is set | not detected | not detected | not detected |
| CLI on PATH | `claude` | `codex` | `copilot` | `zcode`, or the CLI inside `ZCode.app` on macOS | `opencode` |
| Config folder exists | `~/.claude` | `~/.codex` | `~/.copilot` | `~/.zcode` | `$XDG_CONFIG_HOME/opencode`, else `~/.config/opencode` |
| Files in the repo | `CLAUDE.md`, `.claude` or `.mcp.json` | `.codex` or `AGENTS.md` | `.github/copilot-instructions.md` or `.github/agents` | `.zcode` | `opencode.json`, `opencode.jsonc`, `.opencode/opencode.json(c)` or `.opencode/agents` |

`CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `COPILOT_HOME`, `ZCODE_HOME`, `CURSOR_HOME`, `GEMINI_HOME`, `ANTIGRAVITY_HOME`, `WINDSURF_HOME`, `CLINE_HOME` and `AIDER_HOME` move a host's config folder, and `init` follows them. `XDG_CONFIG_HOME` does the same for OpenCode when it is an absolute path.

Additional hosts detected by repo markers or config folders (no GUI binary is ever spawned by `detect` or `doctor`):

| Host | Env marker | CLI on PATH | Config folder | Repo markers |
| --- | --- | --- | --- | --- |
| Cursor | `CURSOR_AGENT` | — | `~/.cursor` | `.cursor/rules`, `.cursor/mcp.json`, `.cursorrules` |
| Gemini CLI | `GEMINI_CLI` | `gemini` | `~/.gemini` | `.gemini/settings.json`, `GEMINI.md` |
| Antigravity | `ANTIGRAVITY_AGENT` | — | `~/.gemini/antigravity` | `.agent/rules`, `.antigravity` |
| Windsurf | — | — | `~/.codeium/windsurf` | `.windsurf/rules`, `.windsurfrules` |
| Cline / Roo Code | — | — | `~/.cline` | `.clinerules`, `.roo/mcp.json`, `.roo/rules` |
| Aider | — | `aider` | `~/.aider` | `.aider.conf.yml` |

When nothing is found, `init` exits 3 with `no supported host found`. Name the hosts yourself: `ktb init --host claude,codex`.

## What init writes

Everything is inside the repo except the Codex tier profiles. Review the files and commit them. [Work as a team](@/docs/teams.md) says what each engineer then gets from a clone.

For every host:

| Path | Holds |
| --- | --- |
| `ktesio.toml` | the config: `[budgets]` and one `[tiers.<host>]` table per host. An existing file keeps your edits. `init` only appends the table of a host that has none. See [Configuration](@/docs/configuration.md) |
| `.ktesio/cache/` | the local index and run state, git-ignored through `.ktesio/.gitignore` |
| `.agents/skills/<name>/SKILL.md` | the ten skills, one source for every host |
| `AGENTS.md` | the managed rules block (see below) |
| `.ktesio/installed` | the `ktb` version and a hash of the packaged skills, agents and rules. Written by a run that covers every host in `ktesio.toml`, or one whose left-out hosts have nothing to change. See [Updating](@/docs/getting-started.md#updating) |

For each host:

| Host | Skills | Tier routing | MCP entry |
| --- | --- | --- | --- |
| Claude Code | `.claude/skills/<name>`, symlinked to `.agents/skills/<name>` | `.claude/agents/ktb-{fast,balanced,deep,triage,review}.md`, with `model` and `effort` | `.mcp.json` |
| Codex | `.agents/skills/<name>` | `~/.codex/ktb-{fast,balanced,deep}.config.toml`, used as `codex exec --profile ktb-fast` | `.codex/config.toml` (loaded for trusted projects) |
| GitHub Copilot CLI | `.agents/skills/<name>` | `.github/agents/ktb-*.agent.md`; headless `copilot -p --model M --effort E` | `.mcp.json` |
| ZCode | `.agents/skills/<name>` | `.zcode/agents/ktb-*.md`, with `model` and `effort` | `.agents/mcp.json` |
| OpenCode | `.agents/skills/<name>`, read in place and not copied | `.opencode/agents/ktb-{fast,balanced,deep,triage,review}.md`, with `model` only when the tier sets one | `.opencode/opencode.json`, or `.opencode/opencode.jsonc` in place |
| Cursor | `.agents/skills/<name>` + `.cursor/rules/ktesio.mdc` | inline in Cursor UI; custom `[run] cmd` headless | `.cursor/mcp.json` |
| Gemini CLI | `.agents/skills/<name>` + `GEMINI.md` (`@AGENTS.md`) | headless `gemini -p --model M` per tier | `.gemini/settings.json` |
| Antigravity | `.agents/skills/<name>` + `.agent/rules/ktesio.md` | inline in Antigravity; custom `[run] cmd` headless | `~/.gemini/antigravity/mcp_config.json` (user-level, gated behind `--yes`) |
| Windsurf | `.agents/skills/<name>` + `.windsurf/rules/ktesio.md` | inline in Windsurf; custom `[run] cmd` headless | `~/.codeium/windsurf/mcp_config.json` (user-level, gated behind `--yes`) |
| Cline / Roo Code | `.agents/skills/<name>` + `.clinerules/ktesio.md` | inline in Cline / Roo Code; custom `[run] cmd` headless | `.roo/mcp.json` |
| Aider | `.agents/skills/<name>` + `.aider.conf.yml` (`read: AGENTS.md`) | headless `aider --model M` per tier | none (CLI twins: `ktb status`, `pack`, `verify`, ...) |

Details that matter when you read the diff:

- **MCP entry.** Each file gets a server named `ktesio` that starts `ktb mcp`. Other servers in the file stay as they are. For Codex, Claude Code, GitHub Copilot CLI and ZCode, `ktb init` and `ktb update --init` repair only `command` and `args` on an existing entry. They keep your tool permissions, timeouts and other settings. If `ktesio` uses a URL or an incompatible transport, or the entry has invalid launch fields, `init` names the file and stops before writing.
- **Codex permissions.** A new Codex entry sets `default_tools_approval_mode = "approve"`, because `codex exec` refuses MCP calls that would need an approval. If you change or remove this setting, a refresh keeps that choice. If you remove just the server from an installed Codex configuration, automatic refresh leaves it out. Run `ktb init --host codex` to add it back.
- **Deleted Codex config.** If a commit deleted `.codex/config.toml`, `ktb init` with no `--host` and `ktb update --init` leave it deleted and show it as `skipped` with that commit, and `ktb doctor`'s Codex `mcp client` row names the commit. `ktb init --host codex` writes it back.
- **Git worktrees.** A host can start `ktb mcp` in another checkout than the one the session works in: Claude Code starts a project's servers in its main checkout, also for a session in one of its worktrees. When the client answers MCP `roots/list` (Claude Code does), the server asks before each tool call and acts on the checkout of the first root, so records, run state and `verify`'s commit land in the worktree. A first root in a git checkout with no `ktesio.toml` fails the call rather than falling back to the server's checkout. A client that offers no roots gets the folder the server started in, and so does one that never answers, with a note in the reply that says so; there, and for subagents that work in their own worktrees (they share the session's server), run `ktb <tool> --json` from the worktree.
- **Records between calls.** `ktb mcp` reuses parsed records from memory or disk. It compares each file’s metadata, including the inode and change time on Unix, and reads new or changed files again. When a link or an ambiguous timestamp makes reuse unsafe, it reads the file again.
- **Config between calls.** `ktb mcp` reads `ktesio.toml` on every tool call, so an edit to `[verify]`, `[index]`, budgets or tiers applies to the next call with no restart. It parses the file again only when its text changed. A file that no longer parses fails each call with the same error `ktb` gives, until it is fixed.
- **Verify and sync on a worker thread.** `ktb mcp` runs `verify` and `sync` on a thread of their own, so `status`, `recall`, `pack` and `check` are answered while checks run or a sync downloads the model. A second `verify` sent while one is pending gets an error that starts `verify already running`. `plan`, `record`, `digest` and `sync` sent meanwhile wait and run after it, in the order sent, and each reply keeps its request id; a `verify` or a write sent during a `sync` waits for that too. While the sync writes the index, `pack`, `check` and `recall` with `text` answer from the index as it was before it, with a `warning` that says so; with nothing indexed yet, they run right after the first sync. `notifications/cancelled` with the verify's request id kills the running check's process group, and the verify replies with an error that starts `verify cancelled:`. It commits nothing and records no outcome, even when its checks were cached or had all passed. Only a commit already under way finishes, and that verify replies as usual. A new `verify` sent right after the cancel is taken and runs once the cancelled one has stopped. With `[verify] detach = false` on unix the check has no group of its own: only its shell is killed, and the error says what it started may still be running. Windows ends the check's whole tree either way. A JSON-RPC batch is answered as single requests are, its cancels first; one that holds a request for the worker is answered in one array once that request has run, and the server reads on meanwhile.
- **Bad input.** A line on `ktb mcp`'s stdin that is not JSON, or not UTF-8, gets a `-32700` error, and a line over 8 MiB gets `-32600` and is skipped. Both errors carry a null id, since the request's own was not read. The session goes on, and so does a running check: only the end of stdin ends the server.
- **A newer ktb.** A host keeps the `ktb mcp` it started for the whole session. On each tool call the server compares its version with the `ktb` that last wrote the index, with `.ktesio/installed`, and with the `ktb` a restart would start: its own binary or the first `ktb` on PATH, or the shim for a server a mise shim started. It runs that one's `--version` when its file changed, and a shim's also when the index or the stamp first names a newer version, since a shim's file stays the same when an update or a moved pin changes what it runs. One that gives no answer in 5 s is asked on the next two calls too. Only a newer version counts. Then every tool reply has a note as its last content item, after the tool's JSON, with both versions and what to do. If a restart would start the newer `ktb`, or it wrote the index, `record`, `plan`, `verify`, `sync` and `digest` (unless it has `peek` and settles nothing) return an error until the session restarts; a verify already running finishes. A full sync by the older `ktb` takes the index back and ends that too ([Two versions on one cache](@/docs/search.md#two-versions-on-one-cache)). If only the committed `.ktesio/installed` names a newer one, nothing is refused: run `ktb update`, then restart. A newer `ktb` later on PATH, behind a pinned one, changes nothing.
- **Tier agents.** The model and effort in each agent file come from `[tiers.<host>]`. `ktb-triage` runs on the fast tier's model at medium effort, and `ktb-review` on the balanced tier. A tier whose model is `default` gets no `model` line on Copilot CLI and ZCode, and no `model` in a Codex profile: the host picks.
- **Claude Code.** `CLAUDE.md` gets an `@AGENTS.md` import, unless it already has one or is a symlink to `AGENTS.md`. Where symlinks fail, the skill folders are copied.
- **Codex profiles are user-level.** Codex reads profiles only from its home folder. `ktb init` writes them only after you confirm, or with `--yes`. Until then the step shows as `skipped`.

### Rules init follows

- A rerun writes only files whose content changed. With nothing new it writes nothing.
- `ktb init --dry-run` lists what a run would create, update or remove, and writes nothing.
- Inside a host, `init` never prompts. An agent passes `--yes` after asking you.
- `init` never writes through a symlink that leads out of the repo.
- `init` and `ktb import` write config and rules files (`AGENTS.md`, `CLAUDE.md`, `.mcp.json`, `.agents/mcp.json`, `.codex/config.toml`, `ktesio.toml`) through a temp file and one rename, so it is the old file or the new one, never half written. A link inside the repo, such as `CLAUDE.md` pointing at `AGENTS.md`, stays a link and the file it names is written. The file keeps its permissions, the temp file too from its first byte, and a write that fails leaves no temp file and names the file in the error.
- `init` stops with exit 3 and names the file when `AGENTS.md`, `CLAUDE.md`, `.mcp.json`, `.agents/mcp.json` or `.codex/config.toml` exists but cannot be read (not UTF-8, no permission). It writes nothing, so the file keeps its bytes. Only a missing file counts as empty. `ktb doctor` shows such a file as `unreadable`. An OpenCode config it cannot read is `skipped` with a note to add the entry by hand.
- When `.ktesio/installed` names a newer `ktb` than the one running, `init` stops before it writes older files over newer ones. Run `ktb update` first. See [Updating](@/docs/getting-started.md#updating).
- The reply lists each file as `created`, `updated`, `unchanged`, `skipped` or `removed`, and adds `hints`, such as a BMAD or SpecKit layout that `ktb-migrate` can import, or a rule that makes git ignore the records. When it fetched or tried to fetch the embedding model, it also carries `embeddings`: `on (<model>)`, or `off (model not fetched: <why>; run ktb sync)`.

### The AGENTS.md block

`init` keeps one short block in `AGENTS.md`, between two marker comments. Claude Code reads it through the `@AGENTS.md` import. This is the block:

```markdown
<!-- ktesio-build:begin (managed by `ktb init`) -->
## Ktesio Build

Use `ktb-workflow` first for all work. Controlled writes only.

- Code changes: the `ktb-build` skill. Exceptions need a reason and explicit approval.
- Context: start from the ktesio `status` (its `next` says what to do) and `pack` tools, not broad repo reads (no MCP: `ktb <tool> --json`).
- Decisions: `recall` before deciding again, `record` what you decide.
- `ktb-shape` for a new product, big feature or broad goal (a release), `ktb-sync` after a pull or branch switch, `ktb-help` when unsure.
- Don't run other workflow frameworks (BMAD, SpecKit) here; `ktb-migrate` imports them.
<!-- ktesio-build:end -->
```

It tells every session to use `ktb-build` for code changes and the ktesio tools for context, so sessions don't drift to direct edits or another workflow. The MCP server sends the same rule as its `instructions`.

- Only the text between the markers is managed. The rest of the file is yours.
- The block gets the file's own line endings, LF or CRLF. So does what `init` adds to the other files it edits: `CLAUDE.md`, the MCP config files and `ktesio.toml`. A block that differs only in line endings counts as current.
- `ktb verify` fails a task that removed the block.
- While `AGENTS.md` or `CLAUDE.md` still has a BMAD or SpecKit workflow block, `init` writes a block that defers to it until `ktb-migrate` finishes. See [Migrate from BMAD or SpecKit](@/docs/migrate.md).

### Upgrading from older names

The command was called `ktesio` before 0.1. Run `ktb init`: it points the MCP entries at `ktb`, and `ktb doctor` flags any that still start `ktesio`.

Up to 0.0.3, skills and agents were named `kb-*`. `init` removes the `kb-*` skills, links, agents and Codex profiles it wrote earlier. A skill folder loses only its `SKILL.md`, so files you added stay.

- A run that covers every host in `ktesio.toml` removes them all. `ktb init` with no `--host` is such a run.
- A run for only some hosts removes Claude Code's own `kb-*` links and agents when Claude Code is one of them, and leaves the rest, because the old skills and agents call each other by name.
- The Codex profiles in `~/.codex/` go only when Codex is in the run.

What stays shows as `skipped` with the reason, and `ktb doctor` lists it as `old names`.

## Codex tool approvals

When `ktb init` adds a new `[mcp_servers.ktesio]` entry to the project's `.codex/config.toml`, it sets `default_tools_approval_mode = "approve"`. Once you trust the project, Codex automatically approves every tool on that server. This lets `codex exec` run calls it would otherwise refuse because it can't ask you. The same setting applies in interactive sessions. It leaves other servers and your global approval policy alone.

Approval covers every operation a tool offers, including writes. Review the project and its check commands before you trust it.

| Tool | What Codex can do without another prompt |
| --- | --- |
| `status`, `recall`, `pack`, `check` | Read project state, search records, gather code context and check for drift. Searches can refresh the local index. |
| `sync` | Update the index and fetch the embedding model when enabled. |
| `record`, `plan` | Write records, create or change plans and close unfinished work. |
| `verify` | Run task and repo check commands. With `commit` set to true, it can commit changes after the checks pass. |
| `digest` | Show a report or settle an assumption. If `reject` names an assumption and `revert` is true, it can revert that assumption's commits. |

To restrict access, choose a [Codex setting](https://developers.openai.com/codex/config-reference/) and add it under `[mcp_servers.ktesio]` in the project file.

- `disabled_tools = ["verify", "digest"]` blocks both tools, including reports through `digest`.
- `enabled_tools = ["status", "recall"]` exposes only those two tools.
- `tools.verify.approval_mode = "prompt"` asks before every `verify` call, even without a commit. Headless runs can refuse that call.
- `enabled = false` disables the server entirely.

Restart Codex after editing the file. With the generated command, arguments and default approval mode in place, `ktb init` and `ktb update --init` keep these restrictions on refresh. They govern MCP calls only. Shell access to the `ktb` CLI is separate.

## OpenCode

`ktb init --host opencode` writes the MCP entry and tier agents in OpenCode's V2 config format. Everything it writes sits under `.opencode/`, so the repo root gains no file. It needs OpenCode 2 or newer: `ktb doctor` marks the host `partial` below that, with "needs OpenCode 2 or newer".

- **MCP entry.** `.opencode/opencode.json` gets `mcp.servers.ktesio`, a local server that runs `ktb mcp`. Other keys stay as they are. If the repo has `.opencode/opencode.jsonc`, init edits that file in place and keeps its comments. `ktb` owns only `type` and `command` of the entry. Any other member you set on it, such as `enabled` or `environment`, stays, and `ktb doctor` names it and marks the MCP row `partial`.
- **Tier agents.** `.opencode/agents/ktb-{fast,balanced,deep,triage,review}.md`, with `mode: subagent`. An agent has no `model` line while its tier is `default`.
- **Tiers.** `[tiers.opencode]` sets `default` for fast, balanced and deep, which is OpenCode's own model. To pin a tier, set `model` to a `provider/model` you have configured in OpenCode and give it an `effort`. The agent file then gets `model: provider/model#effort`, and a headless run passes `--model provider/model#effort`. The effort rides on OpenCode's model variant.
- **Skills.** OpenCode reads `.agents/skills`, so init copies none.
- **Headless runs.** `ktb run` starts `opencode run --standalone --archived --format json --auto`. The machine-wide deny list goes in `OPENCODE_CONFIG_CONTENT`. `--standalone` gives the run its own server, so that overlay applies, and `--archived` keeps the run out of your session list. Your OpenCode config is not changed. Token use and cost are summed from the `step_finish` events of the run. A run whose output has an `error` event counts as failed, and the event's message is the reason. `KTESIO_OPENCODE_BIN` names a different binary.
- **Repo detection.** A repo counts as OpenCode's with `opencode.json`, `opencode.jsonc`, `.opencode/opencode.json(c)` or `.opencode/agents`. A bare `.opencode` folder does not, because BMAD writes `.opencode/commands` into repos that do not use OpenCode.
- **Subagents are partial.** `plan` runs OpenCode's tasks inline, not through the tier agents, so each task runs in the live session at its own model.

## What doctor shows

`ktb doctor` tests Ktesio Build's own parts and each host, and prints one row per check: `yes`, `partial` or `no`, what it found, and after `->` the fallback in effect. It exits 0 unless `config`, `on PATH`, `mcp server`, `git` or `records in git` is `no`, or the index is damaged or made by a newer `ktb`. Then it exits 3.

**Check the host you intend to use.** Exit 0 and the JSON field `ok` cover global checks. In `ktb doctor --json`, find the entry in `hosts` whose `host` matches your key. Its `ready` is true when the host is configured and the local checks pass for the CLI, skills, MCP client, tier agents or profiles and any required rules import. Built-in limits such as partial token usage don't affect readiness. For a failed check, read `how` and `fallback` in `caps`. A missing host has neither configuration nor a detection signal. To add it, use `ktb init --host <key>`.

For Codex, fix conflicting server URLs, transports and malformed launch fields by hand. Refresh can repair stale string arguments. OpenCode needs a local server with the full command `["ktb", "mcp"]`.

When `ktb update` checks or refreshes a repo, `repo.skipped` counts skipped steps. If any were skipped, `repo.skips` lists each `path` and `note` from `init`. Leave a committed deletion in place unless you mean to restore it. Use `ktb init --yes` only to approve user-level changes. An OpenCode entry that needs a manual edit will still need it.

An example, shortened:

```text
Ktesio Build 0.0.44  /home/you/your-repo
  yes     config              ktesio.toml, hosts: claude, codex
  yes     rules               AGENTS.md block is current
  yes     installed files     what ktb 0.0.44 installs
  yes     on PATH             /home/you/.cargo/bin/ktb, ktb 0.0.44

Codex
  ready   no
  tiers   fast default/low · balanced default/medium · deep default/high
  partial tier profiles       2 of 3 profiles match this repo. Missing ktb-fast.config.toml  -> run `ktb init --yes` (user-level)
  partial mcp client          project not trusted, so Codex skips .codex/config.toml  -> trust the project in Codex, or use the CLI twins

ok
```

Rows for Ktesio Build itself:

| Row | Says |
| --- | --- |
| `config` | whether `ktesio.toml` was found and parses, and the hosts in it |
| `records` | how many record files are valid, and the first invalid one |
| `cache ignored` | whether `.ktesio/.gitignore` ignores `cache/` |
| `records in git` | shown when git ignores new records, such as with `.ktesio/` or `.*` in `.gitignore`: the rule, its file and line. `no`, or `partial` when the rule is in `.git/info/exclude`, where you may have put it to keep the records to yourself |
| `rules` | whether the `AGENTS.md` block is there and current |
| `installed files` | whether the skills and agents are what this `ktb` installs. When they are behind, it names the files `ktb init` would change: the first four and a count of the rest, or the file `ktb init` would stop on |
| `rules conflict` | shown when `AGENTS.md` or `CLAUDE.md` also has a BMAD or SpecKit workflow block |
| `other workflows` | BMAD or SpecKit folders, skills, commands or Claude Code plugins that compete with the `ktb` skills, and the folders an import would read BMAD documents from |
| `old names` | shown when `kb-*` files from before the rename are left |
| `on PATH` | where `ktb` is and its version. Hosts start the MCP server as `ktb mcp`, so it must be on PATH. `partial` when it is older than the latest release the daily update check last saw (run `ktb update`; doctor reads that check's cache and fetches nothing), or when a newer `ktb` later on PATH or in mise's installs loses to it: the row names both and how to use the newer one. A version mise is set to counts as chosen. `no`, with the reason, when that `ktb` can't be started or fails without giving a version (a broken or half-finished install, a binary for another system) |
| `mcp server` | an in-process test: initialize, list the tools, call `status` |
| `git` | git's version, whether the clone is shallow, `core.fsmonitor` and `core.hooksPath` when set, and the free disk space (not on Windows). `no` when git can't read this checkout, with its own words and the fix. `partial` in a shallow clone, with under 1 GB free, and where there is no git repo |
| `index` | files, symbols, edges and vectors in the index, and the commit it was synced at. `no` when `index.db` is damaged: SQLite's `quick_check` reads every page, and the fallback names the remedy (see [Search](@/docs/search.md)). Also `no` when a newer `ktb` made it, with both versions. `partial` while git can't read the checkout, as sync leaves the index as it is |
| `embeddings` | the model and its dimensions, or why search runs without one |

Rows for each host that is in `ktesio.toml` or detected on the machine:

| Row | Says |
| --- | --- |
| `cli` | the host CLI's version, or that it isn't on PATH |
| `installed` | shown when the host isn't in `ktesio.toml`, with the `ktb init --host` command to add it |
| `tier agents` | how many of the five agent files are in place (Claude Code, Copilot CLI, ZCode, OpenCode) |
| `tier profiles` | which Codex profiles are missing or fail to match the repo's model and effort. Other manual settings can stay. `ktb run` passes flags for tiers without a matching profile |
| `rules import` | shown when `CLAUDE.md` doesn't import `AGENTS.md`, or can't be read |
| capability rows | the table below, with `skills` and `mcp client` tested on this machine. For Claude Code, Copilot CLI, ZCode and Codex, `mcp client` is `no` if the server is disabled or its command and arguments don't specify `ktb mcp`. The JSON entries in `.mcp.json` and `.agents/mcp.json` must also use local stdio. A valid Codex entry is `partial` until you trust the project |

On OpenCode, `cli` is `partial` below OpenCode 2, with "needs OpenCode 2 or newer". `mcp client` is `no` when the ktesio entry is missing or runs another command, and `partial` when it carries keys beyond `type` and `command`. `subagents` is `partial` while any of the five files in `.opencode/agents/` is missing.

## What each host can do

Claude Code is the only host where per-task model and effort are a plain `yes`. On Codex and Copilot CLI, a tier's model applies to headless runs, and a live session keeps the one model it started with. ZCode is the other way round: its tier agents carry a model, and a headless run has no model flag. This is the table `ktb doctor` starts from:

| Capability | Claude Code | Codex | Copilot CLI | ZCode | OpenCode |
| --- | --- | --- | --- | --- | --- |
| Per-task model | yes | partial | partial | partial | partial |
| Per-task effort | yes | partial | partial | partial | partial |
| Subagents | yes | partial | partial | partial | partial |
| Parallel subagents | yes | partial | partial | yes | partial |
| Skills | yes | yes | yes | yes | yes |
| MCP client | yes | yes | yes | yes | yes |
| Headless runs | yes | yes | yes | yes | yes |
| Token usage | partial | partial | partial | partial | yes |

| Capability | Gemini CLI | Aider | Antigravity | Cursor, Windsurf, Cline / Roo Code |
| --- | --- | --- | --- | --- |
| Per-task model | partial | partial | partial | partial |
| Per-task effort | no | no | partial | no |
| Subagents | partial | no | partial | no |
| Parallel subagents | partial | partial | no | no |
| Skills | yes | yes | yes | yes |
| MCP client | yes | no | yes | yes |
| Headless runs | yes | yes | no | no |
| Token usage | partial | partial | partial | partial |

Gemini CLI and Aider use the tier’s model in headless runs. Use `ktb run --parallel` for concurrent tasks in separate worktrees. A [focused run](@/docs/run.md#run-a-slice) checks progress between tasks and runs them in order. Aider reads `AGENTS.md` and uses the CLI commands directly. In the editors, pick the model in the UI and set `[run] cmd` for headless work.

What `partial` means on each host, and what Ktesio Build does instead:

| Host | Capability | How it works there | Fallback |
| --- | --- | --- | --- |
| Codex | per-task model | tier profiles for `codex exec --profile`; one model per live session | routing is advice inside a live session |
| Codex | per-task effort | `model_reasoning_effort` in each tier profile | the live session runs at its own effort |
| Codex | subagents | one `codex exec` per task | tasks run in the main session, one after another |
| Codex | parallel subagents | parallel `codex exec` runs | tasks run in sequence: wall time goes up, tokens don't |
| Copilot CLI | per-task model | `copilot -p --model` per tier; custom agents in `.github/agents/` | routing is advice inside a live session |
| Copilot CLI | per-task effort | `copilot -p --effort` per tier | the live session runs at its own effort |
| Copilot CLI | subagents | custom agents `ktb-fast`, `ktb-balanced` and `ktb-deep` in `.github/agents/`; `plan` runs tasks inline here | the live session does each task itself, at its own model |
| Copilot CLI | parallel subagents | parallel `copilot -p` runs | tasks run in sequence |
| ZCode | per-task model | `model` and `effort` in each `.zcode/agents/ktb-*.md` | headless `zcode -p` has no model flag: one model per run |
| ZCode | per-task effort | `effort` in each `.zcode/agents/ktb-*.md` | headless runs use the provider's effort |
| ZCode | subagents | tier agents `ktb-fast`, `ktb-balanced` and `ktb-deep` in `.zcode/agents/`; `plan` runs tasks inline here | the live session does each task itself, at its own model |
| OpenCode | per-task model | `--model provider/model#effort` on the tier's agent file and headless run; a tier at `default` passes none | routing is advice inside a live session |
| OpenCode | per-task effort | the effort rides on the model as `#effort`, so it needs a tier that sets a model | the live session runs at its own effort |
| OpenCode | subagents | tier agents `ktb-fast`, `ktb-balanced` and `ktb-deep` in `.opencode/agents/`; `plan` runs tasks inline here | the live session does each task itself, at its own model |
| OpenCode | parallel subagents | parallel `opencode run` runs | tasks run in sequence |
| every other host | token usage | reported by headless runs, not to tools in a live session | numbers are estimated from pack sizes and labelled as estimates |

### Headless runs, cost and limits

`ktb run` starts the host's CLI once per task. What it can pass and read back differs by host:

| Host | Model and effort per task | Usage read back | Cost in USD | Kept inside the repo by |
| --- | --- | --- | --- | --- |
| Claude Code | `--model` and `--effort` | tokens, streamed, so a killed run still counts | yes | a `--disallowedTools` rule per denied command |
| Codex | `--profile ktb-<tier>` when that profile matches the tier's model and effort, else `-m` (omitted for `default`) and `-c model_reasoning_effort=` | tokens | no | Codex's `workspace-write` sandbox |
| Copilot CLI | `--model` and `--effort` | tokens, from `--usage-output-file` | no: Copilot bills premium requests | a `--deny-tool` rule per denied command |
| ZCode | none: one model per run | tokens, when `zcode -p --json` reports them | no | the prompt only |
| OpenCode | `--model provider/model#effort` when the tier sets a model; none on `default` | tokens, summed from the `step_finish` events | yes, summed from their `cost` | a bash deny rule per denied command, in `OPENCODE_CONFIG_CONTENT` for the run |
| Gemini CLI | `--model` when set, default effort | tokens from the JSON stream | when `cost_usd` is present | the prompt only |
| Aider | `--model` when set, provider’s effort | tokens from the usage line | when reported | the prompt only |
| a custom `[run] cmd` | `KTESIO_MODEL` and `KTESIO_EFFORT` in its environment | a `ktesio-usage:` line it prints | when the line carries one | the prompt only |

What follows from that:

- **Cost.** `ktb report` shows USD when Claude Code, OpenCode, Gemini CLI, Aider or a custom runner reports a price. A `*` marks a release total that lacks prices for some attempts. The digest shows tokens by tier on every host.
- **Spend caps.** A goal run with only `--max-usd` stops after a call that reports no cost. Use `--max-tokens` if a host may omit prices. See [Budgets and cost](@/docs/budgets.md#spend-caps).
- **Deny rules.** The denied commands are the ones that change the machine: `sudo`, system package managers, global installs and toolchain changes. The prompt tells every host to stop and name a missing tool instead of installing it. On ZCode and a custom runner, that prompt is the only guard. [Headless and goal runs](@/docs/run.md) has the list.

`KTESIO_CLAUDE_BIN`, `KTESIO_CODEX_BIN`, `KTESIO_COPILOT_BIN` and `KTESIO_OPENCODE_BIN` name the binary `ktb run` starts. The custom runner is described under [`[run]`](@/docs/configuration.md#run).
