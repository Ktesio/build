+++
id = "dec-ded5qy"
kind = "decision"
title = "Track updater provenance separately and reserve a private backup for rollback"
created = "2026-12-19"
links = ["implements:int-6215cs", "depends_on:dec-hagmny", "depends_on:dec-yhvz0v", "touches:int-9fskdp"]
paths = ["crates/ktesio-cli/src/update.rs"]
tags = ["release"]
+++

The rollback work in #360 leaves int-6215cs ac12 open as int-9fskdp. Binary updates still check SHA256SUMS. Verifying the release workflow and source ref needs its own design because existing installations may have no authenticated GitHub CLI. A checksum alone cannot establish provenance.

When a withdrawn release left a newer install stamp, refresh may move it aside only inside the repo and into an exclusively created directory. The old fixed name .ktesio/installed.old could overwrite an unrelated file. Restore the stamp on failed init and name the saved copy if restoration fails.
