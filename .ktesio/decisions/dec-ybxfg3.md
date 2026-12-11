+++
id = "dec-ybxfg3"
kind = "decision"
title = "A title past its limit is refused; import alone cuts a long heading"
created = "2026-12-11"
links = ["implements:int-d188gs"]
supersedes = ["dec-qejyg8"]
paths = ["crates/ktesio-model/src/ops.rs", "crates/ktesio-cli/src/import.rs"]
subject = "title-overflow"
+++

`record` refuses a title over 120 bytes, or of more than one line, with a usage error that names the limit, and writes nothing; its reply no longer has `moved`. Import still cuts a long document heading at a word and opens the body with the rest, since it can't ask the document again. Why: the cut tail opened the body as a fragment that pack, recall and mirrors showed as its first line (#273), and the bare byte count said nothing (#269); one retry with a shorter title costs less. Not chosen: keeping the whole title, or a higher limit (an older ktb skips a record whose title is over 120 bytes).
