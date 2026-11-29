+++
id = "dec-w9tpgn"
kind = "decision"
title = "init counts only changed tier profiles before asking"
created = "2026-11-29"
links = ["implements:int-cmj2qq", "depends_on:dec-bbw5qb"]
paths = ["crates/ktesio-cli/src/init.rs"]
+++

`user_level_changes` counts a user `Op::File` only when its planned content differs from the one on disk, and a user `Op::Remove` only when the path is there; init asks only when that count is above zero. The match ends in `_ => false`, so new `Op` kinds count as no change.
