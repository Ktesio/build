+++
id = "dec-qejyg8"
kind = "decision"
title = "A title over 120 bytes is cut at a word; the rest opens the body"
created = "2026-11-29"
links = ["implements:int-s55zrc"]
paths = ["crates/ktesio-model/src/ops.rs"]
subject = "title-overflow"
+++

The cut title ends with `...`, and the reply says in `moved` how many bytes went. Extra lines of a title go the same way. Why: refusing it cost a second call.
