+++
id = "dec-3wekgt"
kind = "decision"
title = "A superseding record says what it took; an empty ref drops it"
created = "2026-12-02"
links = ["depends_on:dec-h3ahyt", "implements:int-mn8z2w"]
paths = ["crates/ktesio-model/src/ops.rs"]
tags = ["records"]
subject = "record-carry"
+++

The carry in dec-h3ahyt stays: a superseding record still takes `source`, `ref` and `paths` it is not given. What changes is that it is said. The reply's `inherited` lists the fields taken, and a terminal prints one line with them. An empty `ref` given (`--ref ""`, `"ref": ""`) means none, so a record about something else drops the tracker id and keeps the rest. Not chosen: copying `ref` only with a new flag, which would make every hand rewrite of a tracked story lose its tracker id and cost MCP schema tokens; an empty `source`, since import keys records by it and `--fresh` already drops everything.
