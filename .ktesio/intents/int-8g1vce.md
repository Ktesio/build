+++
id = "int-8g1vce"
kind = "intent"
title = "Paged recall and status replies say they are a page and how to get the rest"
created = "2026-11-29"
+++

A reply that holds only part of what matched must say so, so a count read from one reply is not taken for the whole. Seen migrating a large BMAD repo: `ktb recall` with many ids and `ktb status --left` each gave 20 entries and a `more` number that was easy to miss.

ac1: `recall` with ids returns every id asked for unless `limit` or the reply budget cuts it; a listing by kind still stops at 20.
ac2: a `recall` reply that leaves records out has `total` and a `page` note (`1-20 of 45, next skip 20`), and `skip` returns the next records.
ac3: `status --left` with more than 20 unfinished intents has `total`, a `page` note and `more`, and `skip` lists the next ones.
ac4: the human output of both says which entries of how many it shows and the `--skip` for the next page.
ac5: the MCP `recall` and `status` tools take `skip`, within the schema budget.
