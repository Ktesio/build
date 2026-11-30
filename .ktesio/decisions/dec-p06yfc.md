+++
id = "dec-p06yfc"
kind = "decision"
title = "A story section's own not-pursued mark wins over its tracker key"
created = "2026-11-30"
links = ["depends_on:dec-nga41h"]
paths = ["crates/ktesio-cli/src/import.rs", "crates/ktesio-model/src/util.rs"]
tags = ["import"]
subject = "import-epics"
+++

Before its tracker key, a `### Story N.M` section is read for its own mark: `not pursued` opening its title or `NOT PURSUED` anywhere, a whole status word in capitals opening or ending the title (`DROPPED`), a bracket holding only a status (`(superseded by 9.5)`), or a `Status:`, `Resolution:` or `Resolved` line before its first sub-heading, outside fences. A status said as one stands alone, before a stop or dash, or before `by` and a story number. The mark wins, as a document's own status does, and the story takes the history path dec-nga41h gives a dropped story. `not pursued` joins `status_dropped`. Why: a heading reading NOT PURSUED arrived as open work.
