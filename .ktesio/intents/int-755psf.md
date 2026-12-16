+++
id = "int-755psf"
kind = "intent"
title = "Old and new ktb versions share a repo safely"
created = "2026-12-16"
paths = ["crates/ktesio-mcp/src/lib.rs", "crates/ktesio-store/src/lib.rs", "crates/ktesio-model/src/record.rs", "crates/ktesio-context/src/lib.rs"]
tags = ["mcp", "storage"]
+++

A host keeps the `ktb mcp` it started for the whole session, and teammates, CI and one machine's terminals can run different `ktb` versions on one repo. Today a stale server never says so, an older `ktb` rebuilds a newer one's index on every sync, and a record a newer `ktb` wrote counts as invalid, so what it superseded comes back. One bad byte or one endless line on stdin also ends or fills the server. For people and agents who update `ktb` while sessions run, or who share a repo across versions.

Out of scope: an overlap rule for lock formats, a tool schema change, fixing servers already released.

ac1: a line on `ktb mcp`'s stdin that is not valid UTF-8 is answered with -32700, the next request is answered, and the check of a verify in progress runs on; only the end of stdin hangs up.
ac2: a stdin line over 8 MiB is answered with -32600, the rest of it is skipped without being kept in memory, and the next request is answered.
ac3: once a newer `ktb` than the server has written the repo's index (`meta.ktb`), or the server's binary or the `ktb` a restart starts was replaced by a newer one, every tool reply carries a note naming both versions and the restart, as a content item of its own after the tool's JSON.
ac4: from then on record, plan, verify, sync and a digest that writes return isError naming the restart and write nothing; status, recall, pack, check and a digest with `peek` still answer.
ac5: a newer `.ktesio/installed` when a restart would start no newer `ktb` gives the note, which says to run `ktb update` and then restart, and blocks no tool.
ac6: an equal or older version, a build between releases, and a missing or junk stamp or `meta.ktb` give no note and block nothing.
ac7: an index whose schema is newer than this `ktb`'s is kept: sync, pack and text recall fail naming both versions and the ways out, while `status` still answers; an older schema is still rebuilt.
ac8: a `ktb` that writes the cache stamps `meta.ktb` with its version when the stored one is older, missing or junk, and a sync with nothing to do writes nothing.
ac9: `ktb sync --full` from the older `ktb` rebuilds a newer index for its own schema, keeps run state and sets `meta.ktb` to its own version, so a server of that version takes writes again.
ac10: a pack cached by one `ktb` version is not served by another.
ac11: when `.ktesio/installed` names a newer `ktb`, a record with a field or kind this one does not know loads: its supersedes and links count, `status`'s next is unchanged, and `check` warns naming it.
ac12: ktb refuses to rewrite such a record, so no newer field is lost.
ac13: without a newer stamp such a record stays invalid, and the error adds that it may come from a newer `ktb`.
