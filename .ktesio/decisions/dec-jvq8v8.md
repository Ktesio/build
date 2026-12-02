+++
id = "dec-jvq8v8"
kind = "decision"
title = "record --state keeps the old body with its status lines set, never stdin"
created = "2026-12-02"
links = ["implements:int-v51f0b"]
supersedes = ["dec-wfj894"]
paths = ["crates/ktesio-cli/src/restate.rs", "crates/ktesio-model/src/progress.rs"]
+++

`ktb record intent --supersedes ID --state S` still never reads stdin and still keeps the old body, but the body's own status lines (`Status: x`, `**Status:** x`, `**Status**: x` at a line's start, none inside a code fence) take S, the whole value replaced, so the record no longer says `Status: open` under a `status-done` tag. Its reply says `body: "kept"`, counts `status_lines`, and gives a `hint` with the general form and the record's tags, for another body. Any option besides `--title` is refused with that form instead of a bare "unknown option". Progress reads two intents whose bodies differ only in status values as the same intent, so citations of the old id keep counting.
Why: issue #186. An open stdin must never hang a restate (dec-wfj894), so a body sent there can only be named in the reply, not used.
Not chosen: a non-blocking check for data on stdin (unsound across platforms and pipes that fill late); taking `--tag` here (the general form already does it, with the body).
