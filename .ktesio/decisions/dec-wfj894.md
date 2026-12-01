+++
id = "dec-wfj894"
kind = "decision"
title = "record --state takes its body from the old intent, never stdin"
created = "2026-12-01"
links = ["implements:int-wfxgwb"]
paths = ["crates/ktesio-cli/src/restate.rs"]
+++

`ktb record intent --supersedes ID --state S` never reads stdin. The new record takes its body from the old one; `--title` is the only field it changes besides the status tag. Why: an agent's shell leaves stdin an open pipe that never closes, so reading it to the end made the restate hang there, and the docs already said a restate keeps everything else. To change the body, record the intent again with `--supersedes` and the body on stdin. Not chosen: a short read timeout on stdin (a guess that can cut a slow writer and still waits on every restate).
