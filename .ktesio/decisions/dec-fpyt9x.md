+++
id = "dec-fpyt9x"
kind = "decision"
title = "update --dry-run runs init --dry-run for the repo"
created = "2026-11-29"
links = ["implements:int-e7wcqn"]
paths = ["crates/ktesio-cli/src/update.rs"]
tags = ["update"]
subject = "update-dry-run"
+++

`ktb update --dry-run` in a stale repo said `repo: {stale: true, changed: 0}` and the real run right after changed eight files: the dry run never looked. It now runs the same refresh as the real run with `init --dry-run`, so `changed` and the new `repo.files` are what the real run then reports, and the text output lists the files.

- It asks the running ktb's `init`. When a newer ktb would be installed first, that binary's `init` does the real refresh and its packaged skills may differ; the dry run can't run a binary it has not downloaded, so it says so instead of guessing.
- `files` is in both replies, so a caller can compare them; it is left out when empty.
- A repo that is current for this ktb is not planned. Neither is one whose files a newer ktb wrote when that ktb would be installed first: this ktb's `init` would only refuse. In both cases the newer ktb's `init` still does the real refresh, and the dry run says so.
