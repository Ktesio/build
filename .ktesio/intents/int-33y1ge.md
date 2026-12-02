+++
id = "int-33y1ge"
kind = "intent"
title = "Imported records name the commit that holds their document"
created = "2026-12-02"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

An imported record's `Full text:` or `Source:` line named its document by path alone. Once the document was deleted (a framework retired) or never reached `main` (a held branch), the path led nowhere and no line said which commit held the text. (#167)

ac1: a new or changed record from a document whose text `HEAD` holds names that commit after the path in its `Full text:` and `Source:` lines, `path at <commit>`, and `git show <commit>:./<path>`, run where `ktesio.toml` is, prints the text it was read from.
ac2: `--source-ref <rev>` (repeatable) names commits to pin to before `HEAD`; the first whose file holds the same text wins, and a rev that is no commit is a usage error.
ac3: a document no given commit holds as read (uncommitted, edited, untracked, or outside git) is named by path alone, and the reply's `unpinned` lists it, in a dry run as in an import.
ac4: the pin is not part of a record's hash or of any comparison with a live record, so a re-import over records written before, or pinned to another commit, leaves them `same` and rewrites none.
