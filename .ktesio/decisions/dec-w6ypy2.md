+++
id = "dec-w6ypy2"
kind = "decision"
title = "Token budgets use a bytes/3.5 estimate"
created = "2026-11-26"
+++

CI checks skill files (< 1,200 tokens each) and tool schemas (< 1,500 for all 9 tools) with est_tokens = ceil(bytes / 3.5), conservative for English Markdown and JSON. Numbers are labelled estimated wherever shown. Replace with a real tokenizer only if the estimate proves too loose.
