---
title: "Configuration"
description: "Every ktesio.toml section."
weight: 50
---

`ktb init` writes this file, and you can edit it freely. A rerun of `init` adds new hosts and keeps your edits. Every section is optional, and an unknown key is an error.

```toml
[budgets]
fast = 4000        # context pack tokens per tier
balanced = 12000
deep = 30000
reply = 2000       # max tokens in one tool reply

[tiers.claude]     # one table per host: claude, codex, copilot, zcode
fast = { model = "haiku", effort = "low" }
balanced = { model = "sonnet", effort = "medium" }
deep = { model = "opus", effort = "high" }

[index]
model = "minishlab/potion-base-8M"   # hub name, local folder, or "off"
skip = []                            # extra paths or globs, on top of .gitignore
max_file_kb = 1024

[verify]
commands = []            # run in order, in place of the detected ones (Cargo, npm, Python, Go, ...)
detect = true            # false: with no commands, run none; only task checks, rules and controls
env = {}                 # variables set for every command, e.g. { CI = "1" }
detach = true            # own process group, no stdin; false: run as from the shell (ktb's group, terminal stdin)
require_ac_tests = true  # each intent acceptance check must be cited by a test (int-xxxxxx#ac1); docs/chore tasks cite by commit
timeout_s = 900

[[verify.rules]]
path = "src/pay/**"
require = ["integration"]
levels = { integration = "cargo test --test it" }
coverage = 80.0                      # minimum line coverage, percent
coverage_cmd = "scripts/coverage.sh" # output ends with the percentage

[guard]
leash = 2                # tasks that may build on a costly assumption
always_ask = ["public-api"]
risk = { money = ["src/pay/**"], auth = ["src/auth/**"] }

[run]
host = ""                # a [tiers] key; empty = the host in use
cmd = ""                 # custom runner: sh -c, prompt on stdin, KTESIO_TIER/MODEL/EFFORT/TASK set;
                         # it reports usage with a stdout line "ktesio-usage: TOKENS [USD]" (total
                         # tokens); a goal run stops after a call without one
timeout_s = 1800         # per attempt
stall_s = 600            # stop an attempt that changes no file for this long; 0 = off
max_usd = 0.0            # goal runs: cost cap; 0 = none (a goal run needs this or max_tokens)
max_tokens = 0           # goal runs: token cap; 0 = none
goal_tier = "balanced"   # tier of the session that plans and drives each intent of a goal (fast, balanced or deep)
session_s = 7200         # seconds one intent's session may take, its nested runs included
cap_wait_s = 1800        # seconds to wait for keep, pause or kill when a session reaches the cap; then it pauses

[trackers]
trailers = false         # add the intent's ref as a commit trailer
trailer = ""             # its format, with {ref}
pr = false               # open the slice's PR at slice end (never merges)

[team]
share = false            # refresh .ktesio/learned/<member>.toml on each task commit
```

Codex tiers default to `model = "default"`, which is Codex's own model, tiered by effort. That way no machine-specific model name is committed.

## Environment variables

| Variable | Effect |
| --- | --- |
| `KTESIO_HOME` | the cache folder for the embedding model and the update check |
| `KTESIO_NO_UPDATE_CHECK` | `1` (any value but empty or `0`) turns off the daily check for a newer `ktb` (it is already off when `CI` is set or an agent runs `ktb`) |
| `KTESIO_INDEX_ENDPOINT`, `KTESIO_RELEASES_ENDPOINT` | where `ktb update` reads the crates.io index and release archives (default `https://index.crates.io` and the GitHub releases), for mirrors and tests; https or file only |
| `KTESIO_CLAUDE_BIN`, `KTESIO_CODEX_BIN`, `KTESIO_COPILOT_BIN` | the host binary `ktb run` starts |
| `KTESIO_LINGER_S` | seconds a finished Claude run may stay open before it is ended (default 30) |
