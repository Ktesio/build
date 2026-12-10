+++
id = "int-ns7hfw"
kind = "intent"
title = "plan says a call's direction is true or false, in the skill and when it refuses one"
created = "2026-12-10"
paths = ["crates/ktesio-guard/src/lib.rs", "crates/ktesio-hosts/packages/skills/ktb-build/SKILL.md"]
tags = ["plan"]
+++

A planner read the ktb-build skill's call shape, which names `direction` without its type, and sent `"direction": "ux"`; plan refused it with a bare serde type error (#254).
ac1: the ktb-build skill says a call's `direction` is true or false, and that true means it changes scope or user-facing behaviour, within the skill budget
ac2: plan refuses a call whose `direction` is a string, a number or null with a message that names `direction`, says it is true or false and what true means, and quotes the value given, from `ktb plan` and from the MCP `plan` tool
ac3: a call with `direction` true or false, or without it, plans as before
