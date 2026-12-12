+++
id = "dec-r9j2f7"
kind = "decision"
title = "Checkouts drop the job token except where a step needs it"
created = "2026-12-12"
links = ["implements:int-rxj5kg"]
paths = [".github/workflows"]
tags = ["release"]
+++

Checkouts drop the token once cloned (`persist-credentials: false`). The `publish` job uploads with `gh` and `GH_TOKEN`, so it never needed the token in the checkout's config; the build, crates, test, docs and install jobs never write to a remote. Two keep it: the `meta` job, whose `ls-remote --tags origin` needs it when the repo is private and whose token is read-only, and the tap checkout, which signs in with a short-lived app token scoped to the tap. Not chosen: moving `meta` to `gh api`, a larger change for a read-only token.
