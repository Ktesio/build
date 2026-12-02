+++
id = "int-vg9cj4"
kind = "intent"
title = "update replaces the binary and leaves the repo's files to ktb init"
created = "2026-12-02"
paths = ["crates/ktesio-cli/src/update.rs", "crates/ktesio-cli/tests/update_leaves_repo.rs"]
tags = ["update"]
+++

Issue #159: `ktb update` 0.0.18, run from a repo's main checkout, rewrote two installed skill files and `.ktesio/installed` there without a word first. That repo lands every change through a pull request.

ac1: `ktb update` writes no file of the repo it runs in, after installing a newer ktb and when ktb is already the latest; it replaces only the binary.
ac2: when the repo's installed files are behind the ktb now installed, the reply says so: `repo.files` lists what `ktb init` would change, `repo.next` is `ktb init`, and the text names both.
ac3: `ktb update --init` also refreshes the repo with the new ktb's `init`, as `ktb update` did before, and reports the files it wrote.
