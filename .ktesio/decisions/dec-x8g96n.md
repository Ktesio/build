+++
id = "dec-x8g96n"
kind = "decision"
title = "verify takes the commit message as given and still adds its trailers"
created = "2026-11-29"
links = ["implements:int-a3aqb8", "depends_on:dec-c7hxq1"]
paths = ["crates/ktesio-verify/src/lib.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["verify"]
subject = "verify-message"
+++

`VerifyArgs.message` (CLI `--message`/`-m`, `-` for stdin; MCP `message`) replaces the subject and body verify would write and is taken as given: no cut, no type prefix. The trailers verify generates are appended as before; when the message's last paragraph is itself only `Key: value` lines, they join it with one newline, because git reads only the last paragraph as trailers. A message without `commit` is a usage error, and so is one during a merge, which keeps git's message (dec-efsqhx). The MCP property has no description: both new arguments of this release had to fit the 1,500-token schema budget. Builds on dec-c7hxq1. Why: a review fix whose message should say what was fixed had to be amended by hand.
