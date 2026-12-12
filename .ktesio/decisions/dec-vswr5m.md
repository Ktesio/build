+++
id = "dec-vswr5m"
kind = "decision"
title = "One printable filter for human screens and the digest text"
created = "2026-12-12"
links = ["implements:int-91p6h4"]
paths = ["crates/ktesio-model/src/util.rs", "crates/ktesio-cli/src/main.rs", "crates/ktesio-verify/src/digest_text.rs"]
tags = ["digest"]
+++

`ktesio_model::printable` is the one filter for text a terminal shows: it drops control characters other than newline and tab, and the bidi, zero-width and line-separator characters `impact` already dropped from commit subjects (that set now lives beside it). `emit` passes every human screen through it, and the digest passes its `text` through it, since that JSON field may reach a terminal too. Only the characters go, so a sequence's printable rest (`[2J`) still shows what the text held. JSON keeps each field as stored. Not chosen: stripping whole escape sequences, which needs a parser for each kind and hides what was there; rejecting such characters in record titles, which would not cover commit subjects or existing records.
