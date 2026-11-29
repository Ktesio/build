+++
id = "asm-hsfrtf"
kind = "assumption"
title = "init refuses over a newer stamp"
created = "2026-11-29"
links = ["depends_on:int-q33ghc"]
paths = ["crates/ktesio-cli/src/init.rs"]
tags = ["init"]
confidence = 0.75
leash = 2
+++

A stamp from a newer ktb stops `init`, which asks for that ktb first.

Assumed: refuse rather than overwrite
