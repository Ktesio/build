+++
id = "asm-571knq"
kind = "assumption"
title = "split by section at 6 KB"
created = "2026-11-29"
links = ["depends_on:int-0sv1ab"]
paths = ["crates/ktesio-cli/src/import.rs"]
tags = ["migrate", "naming", "release"]
confidence = 0.8
leash = 50
+++

Split a spec into part intents by the section its checks sit in once the single intent body would pass 6 KB; the parent keeps the summary and depends_on its parts

Assumed: split by section at 6 KB
