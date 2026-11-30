+++
id = "dec-jxvxyg"
kind = "decision"
title = "Cut replies are pages: total, more, a page note and skip"
created = "2026-11-29"
links = ["implements:int-8g1vce"]
paths = ["crates/ktesio-model/src/ops.rs", "crates/ktesio-model/src/progress.rs"]
+++

A reply cut by `limit`, the 2,000-token reply budget or the 20-intent list of `status --left` is a page, and says so: `total` (all that matched), `more` (what comes after) and `page`, a note like `1-20 of 45, next skip 20`. `skip` asks for the next page. Paging keeps every reply inside the budget; an `--all` that ignored it was not chosen, since agents read these replies.

`recall` with ids or `from` returns every record asked for, cut only by `limit` or the budget: asking for 30 by name and getting 20 looked like a count. A listing by kind still stops at 20. A text search has no fixed total: it fetches one match past the page, and while there is one its note reads `1-10 of more matches, next skip 10`, with no `total`.
