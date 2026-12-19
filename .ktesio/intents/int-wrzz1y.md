+++
id = "int-wrzz1y"
kind = "intent"
title = "Measure evidence lost when real task packs reach their limit"
created = "2026-12-19"
links = ["depends_on:int-7wrt2w"]
paths = ["scripts/bench-holdout.py", "scripts/bench-context.py"]
tags = ["bench"]
+++

A smaller pack can return the same file while omitting its decision, required check or related implementation. Small planned fixtures alone cannot measure that loss.

Out of scope: changing the six original fixtures, making paid calls or lowering production limits.

ac1: Freeze additional planned examples with natural context pressure, including multiple files, a superseded requirement, and a scoped control. Keep the original holdouts unchanged and report how many inputs each candidate actually shrinks.
ac2: Compare actual text for current criteria, exclusions, commands, decisions, controls and required signatures across tiers. A negative fixture retaining an ID while dropping its required instruction fails.
ac3: Evaluate an external candidate on identical inputs. Report paired estimated tokens and missing evidence separately from billed tokens. Reject any lost mandatory item or regression on a pinned hit count. Report no reduction when a lower limit never binds.
