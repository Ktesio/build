+++
id = "dec-fpyt9x"
kind = "decision"
title = "update --dry-run asks init --dry-run"
created = "2026-11-29"
links = ["implements:int-e7wcqn"]
paths = ["crates/ktesio-cli/src/update.rs"]
tags = ["update"]
subject = "update-dry-run"
+++

`ktb update --dry-run` in a stale repo said `repo: {stale: true, changed: 0}`, and `ktb update` right after wrote eight paths: the dry run skipped the repo step. It now runs that step as `init --dry-run`, so the count and the new `repo.files` list equal what `ktb update` then reports, and the text output prints the paths.

- It asks the running ktb's `init`. When a newer ktb would be installed first, that binary's `init` does the real work with its own packaged skills. The dry run can't run a binary it has not downloaded, so it says that the newer ktb may touch more.
- `repo.files` is in both replies so a caller can compare them; it is omitted when empty.
- A repo that is current for this ktb is skipped, and so is one whose skills a newer ktb installed when that ktb would be installed first: this ktb's `init` would only refuse it. In both cases the newer ktb's `init` still runs for real, and the dry run says so.
