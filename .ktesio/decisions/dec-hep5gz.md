+++
id = "dec-hep5gz"
kind = "decision"
title = "init owns only type and command of mcp.servers.ktesio and keeps the user's other members"
created = "2026-12-07"
links = ["implements:int-qgbqyf"]
paths = ["crates/ktesio-hosts/src/install.rs"]
tags = ["hosts", "mcp", "init"]
subject = "opencode-ktesio-entry"
+++

`ktb init` owns only the `type` and `command` members of `mcp.servers.ktesio` in OpenCode's config. A stale entry gets those two values spliced in place (and a missing one added); every other member and comment of the entry (`enabled`, `environment`, `timeout`, `// keep`) stays as the user wrote it, and the bytes around the two values do not change.

`ktb doctor` names any other key on the entry and marks the MCP row partial, so an `environment` or `enabled: false` init kept cannot go unseen.
