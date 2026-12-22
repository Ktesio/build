+++
id = "int-xjap1d"
kind = "intent"
title = "Explain why verify requests UX and copy review"
created = "2026-12-22"
ref = "#420"
+++

Reviewers need to see which paths triggered a copy check and what evidence exists before deciding whether the visible text needs review.
ac1: A TSX fixture with only a callback or state change reports a file extension heuristic, never a claim that the label changed.
ac2: A direct JSX label edit and a mixed change identify each triggering relative path and reason without emitting the source text.
ac3: Keep UX and copy lenses for fixtures, product and email changes, keep quiet paths out and omit the explanation when no UI path triggered it.
