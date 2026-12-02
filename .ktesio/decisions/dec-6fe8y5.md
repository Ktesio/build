+++
id = "dec-6fe8y5"
kind = "decision"
title = "source-changed says whether the document changed, by git"
created = "2026-12-01"
links = ["depends_on:dec-ev2jdf", "implements:int-sgempv"]
paths = ["crates/ktesio-verify/src/check.rs"]
tags = ["check"]
+++

The importer still finds `source-changed`; git only words it. For a drifted document, check finds the commit that added each of its records and compares the document there with the working tree (`git diff --quiet <commit> -- <doc>`). The same everywhere: the document is unchanged and this ktb reads it differently, named with its version. Different: the document changed since the import. No commit for a record, or the document not in it: the wording is as before. Not chosen: a hash of the raw document in each record, since records already written have none and an upgrade must not rewrite them; a ktb version in `source`, which would change every hash. Why: after an upgrade, findings blamed documents nobody had edited.
