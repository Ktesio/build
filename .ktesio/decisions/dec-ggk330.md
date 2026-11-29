+++
id = "dec-ggk330"
kind = "decision"
title = "A deferred-work paragraph that opens with bold text is a ledger entry"
created = "2026-11-29"
supersedes = ["dec-xf3fdn"]
paths = ["crates/ktesio-cli/src/import.rs"]
+++

A deferred-work ledger entry is a top-level list item, as before, or a paragraph under a `##` section that opens with bold text (or `~~**`, struck out and so done), in document order with the same done markers. Not entries: a bold line alone, a `**Label:** value` of three words or fewer, a paragraph that holds a column-0 list or ends with `:` before one (its items are the entries), `***` rules and fenced text. Paragraph entries are keyed `p/<first words>`, apart from list entries, so a new one never renumbers an entry's `~n`. Why: ledgers mix both styles, and twelve paragraph entries, open ones among them, were dropped without a word. Not chosen: only counting the skipped paragraphs in the reply.
