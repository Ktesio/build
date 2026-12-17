+++
id = "dec-63s3da"
kind = "decision"
title = "Version skew: an older ktb refuses a newer ktb's index, and sync --full takes it back"
created = "2026-12-16"
links = ["implements:int-755psf", "touches:dec-c01ssz"]
supersedes = ["dec-dsqac3"]
paths = ["crates/ktesio-store/src/lib.rs", "crates/ktesio-index/src/sync.rs", "crates/ktesio-verify/src/lib.rs"]
tags = ["storage", "verify"]
subject = "index-forward"
+++

An index whose schema is older than this ktb's is rebuilt; one that is newer is left alone: `sync`, `pack`, `plan`, `check`, `digest`, `import` and text recall fail with an env error (exit 3) naming both versions, `ktb update` with a session restart, and `ktb sync --full`. They fail ahead of any write (moves, imported records, a slice revert). `status`, recall by id and run state go on, as state tables only gain columns (dec-c01ssz); `verify` commits and puts the refusal in `index_error`.

`ktb sync --full` is the deliberate way back (a pin moved back, a bisect): it rebuilds a newer index, keeps run state and lowers `meta.ktb`, also when the schema is the same. Until then `ktb doctor` fails, as with a damaged cache: exit 3 sends people to it.

`meta.ktb` names the newest ktb that wrote the index, for this error and for an outlived server (dec-k2q99f). It is set only inside another write, and only when the stored version is older, missing or junk: a sync with nothing to do writes nothing (dec-w48jmf). The pack cache key holds the version, as another version may rank or render differently.

Why: rebuilding in turn, as dec-dsqac3 had it, cost 0.8-1.1 s CPU and every vector on each call on 273 files while an old `ktb mcp` lived beside a newer command line. Not chosen: refusing to open the cache, which would stop run state too.

Still holds from dec-dsqac3: every sync checks the schema on open and again under its write lock, starting over when it changed; a cache update that fails after verify's commit goes in `index_error`, and the reply and exit code stand. int-x1zf0g restates int-jcpzfq without the rebuild of a newer index.
