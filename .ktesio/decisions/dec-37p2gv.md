+++
id = "dec-37p2gv"
kind = "decision"
title = "A story file matches a tracker key BMAD cut short by its N-M number"
created = "2026-11-29"
links = ["depends_on:dec-hyny2d"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
subject = "import-tracker-keys"
+++

A story file matches its sprint-status.yaml key by the same name; else by the longest key of its `N-M-` number cut at 64 characters that starts its name; else by the one key its name starts (a quick-flow spec, `spec-N-M-...`, named by a shorter slug); else, when the file reads like a story, by the one key with that number. Why: BMAD cuts keys at 64 characters and spells some slugs differently (`agent-s` for `agents`), so stories lost their status and were listed twice. The number alone is not enough, nor is any key that starts the name: a companion such as `1-1-findings.md` or `1-2-logout-review.md` would take the story's key. A key found these ways that is another file's name beside it is not taken. Leading zeros (`01-02-...`) still need the exact name.
