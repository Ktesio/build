+++
id = "dec-tz9mg0"
kind = "decision"
title = "built_on is computed where a person records, not inside every record write"
created = "2026-12-11"
links = ["depends_on:dec-cz1jfa", "implements:int-nsn91y"]
paths = ["crates/ktesio-guard/src/lib.rs", "crates/ktesio-model/src/impact.rs"]
tags = ["records"]
subject = "supersede-impact-place"
+++

`built_on` is computed in `ktesio_guard::record`, which wraps `ktesio_model::record` and is what the CLI `record` command and the MCP `record` tool call. Commits come from `ktesio_model::impact::built_on` (`git log --topo-order --no-show-signature -z -n50 --since=<created>` over the old decision's paths as literal or glob pathspecs, `more` when cut); unfinished tasks come from the run state, read-only, matched with the `path_matches` rule `plan` uses. Why: `ktesio_model::record` is also called by `import` and `--state` restatements, and a git log per superseded record would slow a bulk import for a list nobody reads there; the model crate cannot read the run state. Not chosen: computing it inside `ops::record`.
