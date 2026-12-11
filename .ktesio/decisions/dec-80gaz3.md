+++
id = "dec-80gaz3"
kind = "decision"
title = "A change of direction has its own skill, ktb-pivot"
links = ["depends_on:dec-tpcrq0", "depends_on:dec-cz1jfa"]
created = "2026-12-11"
paths = ["crates/ktesio-hosts/packages/skills/ktb-pivot"]
tags = ["skills"]
subject = "pivot-skill"
+++

A person who changes direction mid-build (drop a part, redo it another way, re-plan, back work out) gets its own skill, `ktb-pivot`, installed for every host beside the other ktb skills and held to the 1,200-token skill budget. Its description triggers on a change of direction, so the host loads it before any tool is called. The tools carry the mechanics: `status` names a stranded slice, `plan --close` lists a slice's commits and reverts only the ones named, and superseding a decision lists what was built on it.

Why: `ktb-build` is at its 1,200-token cap, and `ktb-shape` is shape-only (it never plans or closes slices). Before this, an agent had to piece the recipe together from four skills and the docs.

Not chosen: a section in `ktb-build` (no budget left); a step in `ktb-shape` (it would plan and close slices, which that skill forbids); tool replies alone (nothing triggers when the person says "do it differently" before a tool is called).
