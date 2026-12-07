+++
id = "int-2ashtb"
kind = "intent"
title = "Plan's questions are asked, and the recommended answer shows once"
created = "2026-12-07"
+++

Plan's question card reaches the person as a real question in hosts that have a question tool, instead of text pasted into the reply that looks like the agent stopped silently or carried on; and the card never shows the recommended answer twice. Today ktb-build says to show the card as given and stop, so Claude Code prints it and ends the turn with no prompt; and render_card inserts `recommend` as an extra option whenever it is not exactly one of `options`, so "hold one interval" and "hold one interval (15 min)" both appear. For every agent that builds with ktb.

Out of scope: changing the card text format or the scoring of which calls are asked; host-specific code in Rust.

ac1: the packaged ktb-build skill tells the agent to ask the card's questions with the host's question tool when it has one (in Claude Code, AskUserQuestion: up to 4 questions, 2 to 4 options each, the recommended option first), and to show the card as given and end the turn only when the host has none; the skill stays under its token budget.
ac2: `plan` refuses a call whose `recommend` is not empty and not exactly one of its non-empty `options`, naming the call, the way it refuses other bad input; nothing is written for that plan.
ac3: a call with a `recommend` and no `options` still renders the recommendation as its one option, and a call whose `recommend` is one of its options renders each option once, the recommended one marked.
