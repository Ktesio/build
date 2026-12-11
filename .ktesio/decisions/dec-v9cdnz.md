+++
id = "dec-v9cdnz"
kind = "decision"
title = "A follow-up of prose and records alone takes its own files' review tags"
created = "2026-12-11"
links = ["implements:int-1n2931"]
paths = ["crates/ktesio-verify/src/lib.rs"]
tags = ["verify"]
+++

verify's review tags for a follow-up on a done task come from the files it changed alone when each is a record or a prose document (`.md`, `.markdown`, `.rst`, `.adoc`): the tags of the task's planned files, which its own review already covered, are left out. Such a follow-up then gets what a `docs` task over the same files gets. Any other follow-up, and a task's first verify, keep the planned files' tags.
Not chosen: no lenses at all for prose (a wrong sentence still needs a read), a rule keyed on the task's kind (the follow-up's own diff is what is reviewed), treating `.txt` (`requirements.txt`, `CMakeLists.txt`) or `.mdx` (it runs JSX) as prose.
Why: a docs fix after a security-tagged task asked for a second task-time review with four lenses (#268).
