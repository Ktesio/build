+++
id = "int-gcccys"
kind = "intent"
title = "Import records each document under its real path and finds it again after cleanup"
created = "2026-11-29"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate"]
+++

An import that read BMAD's documents through a symlinked folder recorded them under the symlink's name, a path git holds no file for, and a re-import from the real folder then brought every document in again. After `--cleanup` removed BMAD's config, the next import no longer read the configured folders at all.
ac1: a document reached through a symlink is recorded under its real path in the repo, in `source` and in the body's Source or Full text line.
ac2: the reply lists each symlink it read through as `links` (`name -> real path`).
ac3: a record imported earlier under a symlink's name is superseded once by the real-path record; no second live record is left.
ac4: when BMAD's config names no folder, import reads the folders its live records came from, so a story edited after `--cleanup` is superseded.
