+++
id = "int-e7wcqn"
kind = "intent"
title = "update --dry-run lists what update would write in the repo"
created = "2026-11-29"
paths = ["crates/ktesio-cli/src/update.rs", "crates/ktesio-cli/tests/update.rs"]
tags = ["update"]
+++

ac1: in a stale repo, `ktb update --dry-run` lists what `ktb update` would write or remove there: `repo.changed` is the count, `repo.files` the paths, and the text output prints them. The dry run itself writes none.
ac2: `ktb update` right after reports that same count and those same paths.
ac3: when a newer ktb would be installed first, the dry run says that ktb's `init` does the work and may touch more.
