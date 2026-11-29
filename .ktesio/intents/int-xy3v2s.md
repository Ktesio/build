+++
id = "int-xy3v2s"
kind = "intent"
title = "Import keeps a PRD requirement's bullets and amendment notes as checks"
created = "2026-11-29"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
+++

Import kept only the opening line of each `FR-n` requirement heading. The bullets under it (a PRD's testable consequences) and its dated `> *(Amended ...)*` notes were lost, and a `Cross-Cutting NFRs` section gave no checks: a 196-check PRD came in with 72.
ac1: each top-level bullet in a requirement heading's body becomes a check that names the requirement (`FR-1: ...`) and its line in the document.
ac2: a quoted amendment note in a requirement's body becomes an `FR-1: Amendment: ...` check with its line.
ac3: the heading's own check (title and first paragraph) stays, and bullets under an acceptance label keep their current form.
ac4: the bullets of a section headed `NFRs` or `NFR` are checks.
