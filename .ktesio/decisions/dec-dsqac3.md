+++
id = "dec-dsqac3"
kind = "decision"
title = "Sync rebuilds an index another ktb version rewrote; errors after verify's commit keep the reply"
created = "2026-12-02"
links = ["implements:int-jcpzfq", "depends_on:dec-c01ssz"]
paths = ["crates/ktesio-store/src/lib.rs", "crates/ktesio-index/src/sync.rs", "crates/ktesio-verify/src/lib.rs"]
tags = ["storage", "verify"]
+++

Every sync checks the stored schema, not only open: when another `ktb` version rebuilt the index for its own schema while this one held the cache, sync rebuilds it for this build's (state tables kept, as dec-c01ssz has it), and checks again under its write lock. After verify's commit lands, a failed cache update goes in `index_error`; the reply and exit code stand. Not chosen: failing with a message naming `ktb sync --full`, since the index is a cache and a rebuild is safe. Cost: two versions working on one checkout each reindex in turn; one version per checkout avoids it.
