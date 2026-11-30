+++
id = "dec-qdf7h1"
kind = "decision"
title = "An older ktb than the repo's stamp does not write an import"
created = "2026-11-30"
links = ["implements:int-att685"]
paths = ["crates/ktesio-cli/src/main.rs", "crates/ktesio-hosts/src/install.rs"]
tags = ["import"]
+++

A writing `ktb import` stops (exit 3) when `.ktesio/installed` names a newer ktb than the one running, whatever the installed files, unless `--force`; the dry run and the text output name that version (`newer`). Why: a dry run by ktb 0.0.11 matched 66 stories and entries to intents a person wrote, then an older ktb 0.0.9 on PATH wrote all of them again. Both paths share one plan, so the gap was the binary. Not chosen: refusing a dry run too, since it writes nothing and helps decide.
