+++
id = "int-rs4tbk"
kind = "intent"
title = "ktb mcp acts on the session's checkout, not the one it started in"
created = "2026-12-03"
paths = ["crates/ktesio-mcp/src/lib.rs"]
ref = "#207"
+++

A host can start `ktb mcp` in another checkout than the one its session works in. Claude Code starts a project's MCP entries in the main checkout, while a session in one of its git worktrees edits and commits there (issue #207, ktb 0.0.22). Every request then read and wrote the main checkout's `.ktesio/`.

ac1: When the client offers MCP roots, each request acts on the checkout of the first root that lies in a checkout, not on the folder `ktb mcp` started in: `record` writes there and nothing lands in the other checkout.
ac2: `sync` and `status` over MCP answer for that checkout, as `ktb status` run there does.
ac3: `verify` with commit commits on that checkout's branch.
ac4: A first root in a git checkout with no ktesio.toml fails the request with a message naming that folder, rather than falling back to the other checkout; a root outside any checkout is passed over.
ac5: A client that offers no roots keeps the folder `ktb mcp` started in. One that offers them and never answers in time is asked once; that folder is then used, and the first reply and each `status` say so. One that has answered keeps being asked, and a missed answer keeps its last one.
