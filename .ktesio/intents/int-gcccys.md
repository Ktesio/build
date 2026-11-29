+++
id = "int-gcccys"
kind = "intent"
title = "Import records each story under its real path, and finds it again after cleanup"
created = "2026-11-29"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
+++

Import read BMAD's stories through a link and recorded them under the link's name, a path git does not hold, so a later import from the real place brought each one in again. After `--cleanup` removed BMAD's settings, the next import read none of the places they named.
ac1: what is reached through a link is recorded under its real path in the repo, in `source` and in the body's Source or Full text line.
ac2: the reply lists each link read through as `links` (`name -> real path`).
ac3: a record imported earlier under a link's name is superseded once by the real-path record; no second live record is left.
ac4: when BMAD's settings name no place, import reads where its live records came from, so a story edited after `--cleanup` is superseded.
