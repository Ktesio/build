+++
id = "int-mpd4ga"
kind = "intent"
title = "Import skips an epics-file story an intent without a source already covers"
created = "2026-11-30"
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["import"]
+++

Stories recorded with `ktb record` before import read epics.md came back as copies, and each epic then depended on the copies.

ac1: An epics-file story with no file that one live intent without a source stands for (its title opens with the story number, or its ref names the story) is not imported; its epic depends on that intent.
ac2: The dry run lists those in `matched`, with the story and the intent id.
ac3: That intent is left as it is: its checks are not rewritten, and a later import changes nothing.
ac4: A near miss (another number, a ref to another file, a number two epics files write) is imported as before.
ac5: --only PATH, repeatable, limits an import to documents under those paths; a path with none exits 2.
