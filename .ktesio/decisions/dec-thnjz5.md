+++
id = "dec-thnjz5"
kind = "decision"
title = "verify's trailers join the message's trailer block by git's rule"
created = "2026-12-02"
links = ["implements:int-kdeerq", "implements:int-a3aqb8", "depends_on:dec-c7hxq1"]
supersedes = ["dec-x8g96n"]
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["verify"]
subject = "verify-message"
+++

`VerifyArgs.message` (CLI `--message`/`-m`, `-` for stdin; MCP `message`, with no description so it fit the 1,500-token schema budget) replaces the subject and body verify would write, taken as given: no cut, no type prefix. A message without `commit` is a usage error, and so is one during a merge, which keeps git's message (dec-efsqhx). Why: a review fix whose message should say what was fixed had to be amended by hand.

Verify's trailers join the message's last paragraph when git reads it as trailers, by `find_trailer_block_start` in git's trailer.c, ported to Rust with git's default settings: every line a trailer (`Token: value`, `Token:value`, a folded line; a URL is none), or a line git writes itself (`Signed-off-by:`, `(cherry picked from commit`) with a quarter of the lines trailers; a line of spaces ends the paragraph. Otherwise they open their own paragraph. They go after the caller's, as `git interpret-trailers` adds them; a merge's `Ktesio-Warn` already goes on through `git commit --trailer`.

Not chosen: a run of `git interpret-trailers` per commit (one more process, and `trailer.*` settings could reorder or drop verify's lines); keeping `Co-Authored-By:` last (GitHub reads co-authors anywhere in the block, and the message stays as given).
