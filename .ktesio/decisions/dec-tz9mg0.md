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

`built_on` is computed in `ktesio_guard::record`, which wraps `ktesio_model::record` and is what the CLI `record` command and the MCP `record` tool call. Commits come from `ktesio_model::impact::built_on`; unfinished tasks come from the run state (`unfinished_tasks`, next to `local_at` in ktesio-guard, read-only). Why: `ktesio_model::record` is also called by `import` and `--state` restatements, and a git log per superseded record would slow a bulk import for a list nobody reads there; the model crate cannot read the run state. Not chosen: computing it inside `ops::record`.

Rules:

- Paths are normalised once (a leading `./` and a trailing `/` trimmed, empty and `.` dropped, repeats dropped) and the same list picks commits and tasks. Ids superseded twice count once. Git runs in the repo root, which can be below the git toplevel, so pathspecs are `:(literal)` and `:(glob)`, never `top`.
- Range: from the commit that added the old decision's file (`git log --diff-filter=A -n1`), taken as `<added>..HEAD`, so commits made before the decision on the same day are not listed. A decision not committed yet has no such commit: every commit on HEAD that touches the paths is read, and kept when its committer date (UTC) is on or after the decision's `created`. No `--since` or `--topo-order`, since a committer-date skew stops that walk early. Commits in the git dir's `shallow` file are skipped, since a grafted root touches every path.
- Bounds: commits are capped at 50 over the whole reply (later decisions get `more` for what is cut), subjects are clipped to 100 characters and lose control and Unicode format characters (bidi marks and overrides, zero-width marks), and `task` is kept only when it is a task id. Tasks are capped at 50 per decision with `tasks_more`.
- `note`: an entry carries a `note` when git failed or is missing, or when the run state exists but cannot be read; a repo without commits or a missing run state says nothing.

It narrows dec-cz1jfa's "planned tasks whose settled calls cited it" to unfinished tasks whose files fall under the paths: the run state does not keep which decision settled a call, so the list can name a task that never cited the decision, and misses one that did but touches other files.
