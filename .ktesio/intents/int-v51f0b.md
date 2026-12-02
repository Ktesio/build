+++
id = "int-v51f0b"
kind = "intent"
title = "record --state sets the kept body's status line and says it kept the body"
created = "2026-12-02"
links = ["depends_on:int-wfxgwb"]
paths = ["crates/ktesio-cli/src/restate.rs", "crates/ktesio-model/src/progress.rs"]
+++

`ktb record intent --supersedes ID --state done` copied the old body word for word, so an imported intent's own `Status: open` line stayed while its tag became `status-done`: the record contradicted itself. The reply did not say the body was the old one, and `--tag` was refused as an unknown option with no word about the form that takes it (issue #186).
ac1: `--state S` writes the old body with each of its own status lines (`Status: x`, `**Status:** x`, outside code fences) set to S; every other line is kept, and stdin is still never read: it finishes while stdin is an open pipe that is never closed.
ac2: the reply says the body was kept (`body: "kept"`) and names the form that takes a new body: `ktb record intent --supersedes ID --title T --tag ... < body`.
ac3: any option `--state` does not take, such as `--tag` or `--link`, is refused with a message naming that form.
ac4: a restated intent whose body differs from the old one only in its status lines is still the same intent: what tests cited under the old id counts for it.
