+++
id = "dec-8sgkq6"
kind = "decision"
title = "Parsed records kept per kind listing, across MCP calls on unix"
created = "2026-12-13"
links = ["implements:int-07akh7", "implements:int-ed2rw5"]
supersedes = ["dec-0cr82d"]
paths = ["crates/ktesio-model/src/record.rs", "crates/ktesio-mcp/src/lib.rs"]
tags = ["perf", "mcp"]
+++

`Repo::load` keeps what it parsed, per kind, in the `Repo` (shared by its clones), and reuses it while that kind's folder lists the same `.md` files with the same sizes and modified times and, on unix, the same inodes and change times (with nanoseconds), read without following links. Each load lists the folders and reads the file times, which costs a fraction of parsing. A kind is parsed again on every load while its listing cannot vouch for a file: a symlink (its target can change without the link), or a file whose modified or change time is in whole seconds and less than 2 s old (a racy-timestamp rule, for file systems with one-second times). A write through the `Repo` drops nothing: a new file changes only its own kind's listing. A symlink to nothing is reported as `a link to nothing` in `bad`; a file gone between listing and reading is left to the next load. Callers keep their own loads, so sync, `recall`, `check` and `digest` share one parse because they share the `Repo`. A write through any path, another process's move under the moves lock included, is seen because the listing changes.

The MCP session keeps one `Repo` for its life. On unix it keeps the parsed records between tool calls too: the listing above already sees an edit made between calls, so a second `status` parses nothing and an edit re-parses only its own kind. It still drops them before each call off unix, where a listing is names, sizes and modified times only and a same-size edit that keeps the modified time to the nanosecond would go unseen, and when `.ktesio` or a kind folder is a symlink, which can be pointed at another folder (decided by Islam in the 2026-12-12 performance plan, item D2). This replaces dec-0cr82d's rule that the MCP session drops the parse before every call.

Why: the drop made each MCP call parse every record again, about 23 ms CPU on 400 records; a server answering many calls in a session paid it each time.

Not chosen: dropping it only on known writes, which would hide what another process wrote, and the moves lock depends on reading that again; hashing file contents, which reads every file anyway; per-file reuse inside a kind, which needs a listing per file and saves little next to one kind's parse. Left open: a file system whose change time does not move on a write; the racy rule covers ones with one-second times.
