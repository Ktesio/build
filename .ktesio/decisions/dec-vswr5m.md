+++
id = "dec-vswr5m"
kind = "decision"
title = "One printable filter for human screens and the digest text"
created = "2026-12-12"
links = ["implements:int-91p6h4"]
paths = ["crates/ktesio-model/src/util.rs", "crates/ktesio-cli/src/main.rs", "crates/ktesio-verify/src/digest_text.rs"]
tags = ["digest"]
+++

`ktesio_model::printable` is the one filter for text a terminal shows: it drops control characters other than newline and tab; bidi embeddings, overrides and isolates and the line and paragraph separators, which reorder or break what a reader sees; invisibles with no job in text (zero width space, word joiner, byte order mark); and tag characters (U+E0000..E007F), which hide words from a person but not from a model. It keeps the zero width non-joiner and joiner (Persian, emoji) and the directional marks, which written languages need. `impact` keeps its own stricter set for the subjects in a record reply (dec-tz9mg0 drops every bidi and zero-width mark there). `emit` passes every human screen through it, the error line `ktb` prints on failure too, and the digest passes its `text` through it, since that JSON field may reach a terminal or a model. Only the characters go, so a sequence's printable rest (`[2J`) still shows what the text held. JSON keeps each field as stored. Not chosen: stripping whole escape sequences, which needs a parser for each kind and hides what was there; rejecting such characters in record titles, which would not cover commit subjects or existing records.
