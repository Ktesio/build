+++
id = "dec-87rphj"
kind = "decision"
title = "A story's epics-file section stays in its source hash; text a takeover drops is listed"
created = "2026-12-02"
links = ["implements:int-rm0p4w", "depends_on:dec-depwmx"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
subject = "import-story-match"
+++

A story read from its own file still has its epics-file section, which no record reads. A digest of that section (of both, when two epics files write the story) follows the hash in the story's `source` (`path#hash.digest`), and a digest of those digests follows its epic's, so an edit there makes both `changed`; the story's `changes.section` names the section. When the story's file takes over its record (the section's, or one written by hand), `changes.text_dropped` lists each line of the section that neither record holds, once, in the dry run and the import. A record whose `source` has no digest (written before) matches on the rest and stays `same`, in `import` and `check`: nothing is rewritten, and an edit there shows from its next rewrite. Not chosen: carrying the lines into the story's intent (an intent holds a summary and checks, dec-depwmx); one digest for the whole epic, which hides which story moved.
