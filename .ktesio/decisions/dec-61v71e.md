+++
id = "dec-61v71e"
kind = "decision"
title = "Match pack controls against explicit file paths before indexing"
created = "2026-12-19"
links = ["implements:int-mgrbch", "depends_on:dec-dzf49q", "depends_on:dec-7pp0y4"]
paths = ["crates/ktesio-context/src/lib.rs", "crates/ktesio-cli/tests/pack_boundaries.rs"]
tags = ["pack"]
+++

A task can create a file. Looking only at indexed files let both a planned task and --file src/new.rs omit controls for src/new.rs and src/*.rs.

Use the same scope check when selecting controls and reserving their minimum lines. Check concrete paths from the task, record or --file directly as well as indexed seeds. Expand wildcard inputs through the index as before. This leaves code selection and other record ranking alone. Change the pack cache prefix so an earlier build cannot return a pack missing those controls.
