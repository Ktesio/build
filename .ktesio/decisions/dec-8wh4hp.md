+++
id = "dec-8wh4hp"
kind = "decision"
title = "built_on lists the commits that cite a decision and counts the rest"
created = "2026-12-12"
links = ["implements:int-66hah2", "depends_on:dec-cz1jfa", "depends_on:dec-tz9mg0"]
paths = ["crates/ktesio-model/src/impact.rs", "crates/ktesio-cli/src/main.rs"]
tags = ["public-api"]
subject = "supersede-impact"
+++

`built_on[].commits` lists only the commits that touch the old decision's paths and cite it; the others that touch the paths are counted in `path_only`, with the newest three in `path_only_newest`. This narrows dec-cz1jfa's "the commits ... that touch its `paths`"; the range, bounds and `note` of dec-tz9mg0 stay.

A commit cites the decision when it changes a record citing it (any link or `supersedes` to it, or its id in the body, records of every kind), or when its message names, as a whole word, the decision, an intent the decision links to, or an intent that cites it or restates one of those along `supersedes`. It costs two more history walks per superseded decision (the citing record files; fixed-string `--grep`s over the paths), then a whole-word read of the matched messages.

Why: a decision about a big shared file (the verify crate's `lib.rs`) listed 11 to 54 unrelated commits, so the list could not tell the person what the old choice shaped.

Not chosen: dropping the path-only commits without a word, since a commit that forgot its trailers is still worth a look; listing them all apart, which brings the noise back; matching message ids as plain substrings.
