+++
id = "dec-9grtds"
kind = "decision"
title = "A linked folder cannot stand in for a tracked directory in a glob"
created = "2026-12-19"
links = ["implements:int-a5z24j", "depends_on:dec-vn1req", "depends_on:dec-gqhfd2"]
paths = ["crates/ktesio-verify/src/check.rs"]
tags = ["check"]
+++

After a folder is replaced by a symlink, `git ls-files` still lists the deleted files below it until the deletion is staged. A file at the link target can then hide a `gone` finding, even when the target is outside the checkout.

For each matching name from the shared Git listing, `check` walks the parent directories from the repo root with `symlink_metadata`. Each must be a directory in its own right, even for links pointing inside the checkout. The final component keeps the existing `repo_file` rules. Literal paths keep their own lookup.
