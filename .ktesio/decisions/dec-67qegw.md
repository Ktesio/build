+++
id = "dec-67qegw"
kind = "decision"
title = "Import and check share one comparison of documents with records"
created = "2026-12-16"
links = ["implements:int-15zrzw", "depends_on:dec-ev2jdf", "depends_on:dec-hq60d9"]
paths = ["crates/ktesio-cli/src/import.rs", "crates/ktesio-cli/tests/import_corpus.rs"]
tags = ["import"]
subject = "import-sameness"
+++

`import` and `check` compare the documents with the records in one function, `compare` in `import.rs`: what is `same`, what a rewrite carries (a hand state, a hash-only difference), what a hand-written record settled, what moved. An import writes what it says. `check` reports, of the items it calls `changed`, those whose live record is at the item's own place, or at the place an older import keyed it by. New, moved and revived documents stay out of `check`, as dec-ev2jdf says.

Where the two differed, import's answer holds. `check` did not know a settled or moved record, so it took an epic whose story a decision had settled for changed whenever the epic's hash moved (stories in another order, the story's file in another folder), and named an import that then wrote nothing.

`crates/ktesio-cli/tests/import_corpus/` holds one folder per source format, with the edits made to its documents after an import, and `import_corpus.rs` the invariants each must meet. A new import bug is a row there, seen to fail first.

Why: import takes the most fixes, and a rule added for one side had to be repeated for the other. Not chosen: moving the 41 `import_*` point tests into the corpus, which is churn.
