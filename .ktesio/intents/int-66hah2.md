+++
id = "int-66hah2"
kind = "intent"
title = "built_on lists only the commits that cite the superseded decision"
created = "2026-12-12"
links = ["depends_on:int-nsn91y", "depends_on:dec-cz1jfa"]
paths = ["crates/ktesio-model/src/impact.rs", "crates/ktesio-cli/src/main.rs"]
+++

Superseding a decision whose paths include a big shared file listed dozens of commits that never had anything to do with it, so the person could not see what the old choice really shaped. This narrows ac1 of int-nsn91y.

Out of scope: ac2 of int-nsn91y, which stays matched by files.

ac1: `built_on[].commits` keeps only the commits that touch DEC's `paths` and also cite DEC: they change a record that links to DEC, supersedes it or names its id in the body, or their message names DEC, an intent DEC links to, or an intent that cites DEC, or any intent on those intents' `supersedes` chains, older or newer.
ac2: the other commits that touch DEC's `paths` are counted in `path_only`, with the newest three in `path_only_newest` (`sha`, `subject`, `task`); both are left out when there are none, and a terminal prints them under `Built on DEC:`.
ac3: an id inside a longer word (`dec-abc1234`, `xdec-abc123`) does not count as naming it.
ac4: `docs/content/docs/records.md`, `cli.md` and `agents.md` say what `commits` and `path_only` hold.
