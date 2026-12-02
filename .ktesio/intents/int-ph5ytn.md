+++
id = "int-ph5ytn"
kind = "intent"
title = "A failing warn control is named in the commit"
created = "2026-12-02"
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

A test red by design until an operator step (a build guard that passes once a deploy-time key is set) made `verify merge --commit` fail, and nothing recorded such a known failure. A `control` with severity `warn` already runs a check without blocking, but its failure showed only in the reply.

ac1: a failed warn control in scope is listed in `flags` and named in the task's commit as a `Ktesio-Warn: <control id>` trailer among the ones verify writes, also under a `--message` of its own.
ac2: `verify merge --commit` keeps git's merge message and adds the same trailer.
ac3: a warn control that passes adds no trailer, and a control with severity `error` that fails still blocks the commit.
