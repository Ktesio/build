+++
id = "dec-kqyg8m"
kind = "decision"
title = "Group repeated stale warnings by first changed path on the check screen"
created = "2026-12-19"
links = ["implements:int-rjfqad", "depends_on:dec-pyed2n"]
paths = ["crates/ktesio-cli/src/main.rs"]
tags = ["check"]
+++

On a terminal, ktb check groups stale findings with the same severity and first changed file. Each group lists every full record id once, with a count of additional changed files for that id. It points to the same scope with --json for individual messages and explains how to confirm one record that still holds. The first file comes from the sorted files on the finding. Grouping by the entire file list leaves too many separate rows when the same file changes alongside different neighbors. Listing each record under every file would repeat ids and could expose paths beyond those already shown. Isolated findings and other kinds keep their original messages. The summary counts findings, and the same printable filter applies to the whole screen. JSON and confirmations stay per record.
