+++
id = "int-rxj5kg"
kind = "intent"
title = "actions/checkout keeps no token for later job steps"
created = "2026-12-12"
paths = [".github/workflows"]
tags = ["release"]
+++

A checkout keeps the job's token in the workspace's checkout config unless told not to, so every later step of the job, and anything a build script starts, can read it. The `publish` job's token may write contents.
- ac1: every `actions/checkout` under `.github/` sets `persist-credentials: false`, except in the `meta` job (read-only token; its `ls-remote` needs it when the repo is private) and the tap checkout (it signs in with its own app token); a test fails when a new checkout leaves it out.
