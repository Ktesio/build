+++
id = "dec-zg89c2"
kind = "decision"
title = "verify's message replaces its own; trailers join the message's trailer block"
created = "2026-12-09"
links = ["implements:int-74q2qm", "implements:int-kdeerq", "depends_on:dec-c7hxq1"]
supersedes = ["dec-thnjz5"]
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["verify"]
subject = "verify-message"
+++

`VerifyArgs.message` (CLI `--message`/`-m`, `-` for stdin; MCP `message`, with no description so it fit the 1,500-token schema budget) replaces the subject and body verify would write, taken as given: no cut, no type prefix. The trailers verify generates are appended; when the message's last paragraph is itself trailers by `interpret-trailers` rules, they join that block, else they start their own. A message without `commit` is a usage error. During a merge the message replaces MERGE_MSG (see the verify-merge decision). Why: a review fix whose message should say what was fixed had to be amended by hand.
