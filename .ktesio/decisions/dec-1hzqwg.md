+++
id = "dec-1hzqwg"
kind = "decision"
title = "Import changes are read before writing, against the superseded record"
created = "2026-11-30"
links = ["implements:int-0hrp2c"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

`changes` is worked out once, after `same` and `changed` are settled and before anything is written, against the record each item supersedes, so a dry run and the import give the same. A link to a part that is rewritten too keeps the old id and is listed in `relinked`, since its new id is unknown until written; a part not written yet is named by `path@key`. Checks and text compare without number or `(line N)`, so a shifted document says only `lines`. A part the write would drop (`--only`) is no link. Lists stop at five, `more` counting the rest per list, to keep a large reply short. Not chosen: a full text diff.
