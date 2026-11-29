+++
id = "int-e7wcqn"
kind = "intent"
title = "update --dry-run names what the refresh would change"
created = "2026-11-29"
paths = ["crates/ktesio-cli/src/update.rs", "crates/ktesio-cli/tests/update.rs"]
tags = ["update"]
+++

ac1: in a repo whose installed files are stale, `ktb update --dry-run` reports the files the refresh would create, update or remove: `repo.changed` counts them and `repo.files` names them, and the text output lists them. It writes nothing.
ac2: the real `ktb update` right after reports the same count and the same files.
ac3: when a newer ktb would be installed first, the dry run says that ktb's `init` does the refresh and may change more.
