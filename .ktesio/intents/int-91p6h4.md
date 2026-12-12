+++
id = "int-91p6h4"
kind = "intent"
title = "Terminal screens print commit and record text without control sequences"
created = "2026-12-12"
paths = ["crates/ktesio-model/src/util.rs", "crates/ktesio-cli/src/main.rs", "crates/ktesio-verify/src/digest_text.rs"]
tags = ["digest"]
+++

Human output shows commit subjects and record titles and bodies, which anyone who can push a commit or a record writes. The digest's text kept ESC and other control characters from a commit subject, so a subject holding an OSC 52 sequence could write the reader's clipboard or retitle the terminal when `ktb digest` printed it; record titles reject only newlines.
- ac1: one shared filter drops control characters other than newline and tab, bidi overrides and isolates, line separators, meaningless invisibles and tag characters, from every human screen `ktb` prints, its error line, agent output it echoes, and the digest's `text`; joiners and directional marks that words need stay, and JSON fields keep their data as stored.
- ac2: a commit subject or record title holding ESC, BEL or a bidi override prints none of them in `ktb digest` or `ktb recall` on a terminal, nor in the digest's `text`.
