+++
id = "dec-kkf3wf"
kind = "decision"
title = "A document that only moved keeps the states set on its records"
created = "2026-12-16"
links = ["implements:int-15zrzw", "depends_on:dec-yr26bg", "depends_on:dec-67qegw"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
subject = "import-moved-documents"
+++

A document that moved to another folder is the same document: its records keep the state a person or a ktb move set on them, as they do where they are, until the document gives a new word. dec-yr26bg let the file's word win for any record matched at another place. That now holds only where a story's own file takes over its epics section's record, since the file is a new statement.

A document counts as moved when its old file is gone and the file name and section key are the same, with two folders of the path or the title in common, or when another whole document moved between the same two folders. So a renumbered SpecKit feature's plan, whose titles name the folder, follows its spec.

Why: renaming an output folder put every story ktb had finished back to the state its file gave, and a renumbered feature had its plan's decisions twice.
