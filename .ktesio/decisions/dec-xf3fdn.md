+++
id = "dec-xf3fdn"
kind = "decision"
title = "A deferred-work paragraph that opens with bold text is a ledger entry"
created = "2026-11-29"
links = ["depends_on:dec-hyny2d"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
subject = "import-deferred"
+++

A deferred-work ledger entry is a top-level list item, as before, or a top-level paragraph that opens with bold text and says more than a label, in document order and with the same done markers. A bold line alone, a paragraph that heads a list (one in it or right after it), and text in a code fence are not entries; the list's items are. Why: ledgers mix both styles, and twelve paragraph entries, open ones among them, were dropped without a word. Not chosen: only counting the skipped paragraphs in the reply; once they are entries there is nothing left to count but labels.
