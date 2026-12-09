+++
id = "dec-6cbtq9"
kind = "decision"
title = "init refuses over a newer stamp"
created = "2026-12-09"
links = ["depends_on:int-q33ghc"]
supersedes = ["asm-hsfrtf"]
paths = ["crates/ktesio-cli/src/init.rs"]
tags = ["init"]
+++

init.rs refuses a stamp from a newer ktb and says to update

A stamp from a newer ktb stops `init`, which asks for that ktb first.

Assumed: refuse rather than overwrite
