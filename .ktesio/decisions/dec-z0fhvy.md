+++
id = "dec-z0fhvy"
kind = "decision"
title = "A rejection opens by saying what does not hold and quotes the rest"
created = "2026-12-11"
links = ["implements:int-x3qw0x", "depends_on:dec-4sx8xk"]
paths = ["crates/ktesio-verify/src/digest.rs"]
tags = ["verify"]
+++

The decision `ktb reject ASM` writes opens with `Rejected ASM: "<title>" does not hold.`, then the `--note` as `Instead: <note>`, then the ruled-out text as a `> ` quote under "What it assumed, now ruled out". `accept` is unchanged. Not chosen: dropping the old text (the record of what was tried stays, as dec-4sx8xk asks); rewriting it as a negation by rule (a sentence can't be negated reliably). Why: the copied text read as holding (#264).
