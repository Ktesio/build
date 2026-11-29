+++
id = "int-v6tc5t"
kind = "intent"
title = "A story file matches its tracker key when BMAD cut the key short"
created = "2026-11-29"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
+++

BMAD cuts sprint-status.yaml keys at 64 characters, so a story file with a longer name matched no key: the story came in without its tracker status and was listed both as a key without a file and as a file without a key.
ac1: a story file whose name starts with a tracker key of its `N-M-` number matches that key, and is in neither list.
ac2: the file takes that key's status.
ac3: only a key cut at 64 characters counts as cut, and of several the longest wins; failing that, a quick-flow spec (`spec-N-M-...`) takes the one key its name starts, a file that reads like a story the one key with its number (a slug spelled another way), and a companion such as `1-1-findings.md` or `1-2-logout-review.md`, or a file beside one named after the key, none.
