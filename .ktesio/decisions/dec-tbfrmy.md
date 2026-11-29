+++
id = "dec-tbfrmy"
kind = "decision"
title = "Cost of being wrong is computed in Rust, not judged by the model"
created = "2026-11-29"
links = ["implements:int-rjk94g"]
supersedes = ["dec-d5rf8q"]
paths = ["crates/ktesio-guard/src/guard.rs", "crates/ktesio-guard/src/lib.rs"]
tags = ["guard"]
subject = "ask-policy"
+++

Each call the planner would make is scored from reversibility (hard tags and words: schema, money, auth, public API, dependencies), direction (scope, user-facing behaviour) and fan-out (tasks built on it). Confident and cheap: assume with a long leash (50). Confident and costly: assume with the configured leash (default 2). Unsure and cheap: probe. Unsure and costly, user-facing copy, or an always_ask tag: ask. Asks reach the person as one card rendered by Rust: every copy or always_ask one, then the costliest others up to 3 in all; the rest become question records the card names. Why: asking costs the person's attention and stalls threads; the model's own sense of importance is not reliable or cheap, and a question the rules require must not be lost to the cap.
