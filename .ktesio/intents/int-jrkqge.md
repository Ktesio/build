+++
id = "int-jrkqge"
kind = "intent"
title = "Import keeps deferred-work entries written as bold-led paragraphs"
created = "2026-11-29"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
+++

Import read a BMAD deferred-work ledger's list entries only, so an entry written as a top-level paragraph that opens with bold text (`**N2 — the handler glue.** It is ...`) was dropped without a word; one repo lost twelve, open ones among them.
ac1: a top-level paragraph that opens with bold text and says more than its bold label becomes a deferred intent, like a list entry, with the same status rules.
ac2: a bold label alone on its line, or a paragraph that heads a list (in it or right after it), is not an entry; the list's items still are.
ac3: list entries keep their records: a ledger with no such paragraphs imports as before.
