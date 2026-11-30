+++
id = "dec-tt4tnh"
kind = "decision"
title = "An epics-file story goes to the one intent without a source that names its number"
created = "2026-11-30"
links = ["depends_on:dec-nga41h"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["unattended", "import"]
subject = "import-story-match"
+++

An epics-file story with no file of its own and no live imported record is left to the one live intent without a source that stands for it: the title opens with its number (`N.M:`, `Story N.M`, `KEY-N.M:` with an upper-case key, the number ending there) and shares a word with the story's title, or the `ref` names it (`path#Story N.M`, `KEY-N.M`, its tracker key). Another number or a ref to another file rules an intent out; two candidates, or a number another epics file also writes with no ref to this one, leave the story imported as before. The epic depends on that intent, which is never rewritten; the reply lists it in `matched`. `--only` limits the sources written. Why: false matches cost more than a copy.
