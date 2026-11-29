+++
id = "dec-4s1sgp"
kind = "decision"
title = "A requirement heading's bullets and amendment notes are checks that name it"
created = "2026-11-29"
links = ["depends_on:dec-hyny2d"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
subject = "import-requirements"
+++

A requirement heading (`FR-1: ...`) keeps its own check, its title and first paragraph, and each top-level bullet in its body is a check too, outside code fences, acceptance blocks and labels that hold notes (`**Out of scope:**`; labels of consequences, behaviour, rules or constraints count), and so is each quoted note that opens with `Amended` or `Amendment`: `FR-1: <text> (line N)` and `FR-1: Amendment: <text> (line N)`. The id makes the check readable outside its part, and two requirements with the same bullet stay two checks. An acceptance block under the heading keeps its form. The heading's statement is its first paragraph before the bullets, and a heading that is also acceptance-like (`NFR-3: Success rate`) gives each bullet once. A heading or label with the word `NFR` or `NFRs` is acceptance-like. Why: a PRD's testable consequences sit as bullets under each requirement, and import kept one check per requirement, 72 of 196. Re-importing such a PRD supersedes its records once, as their text changes.
