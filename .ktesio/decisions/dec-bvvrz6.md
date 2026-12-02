+++
id = "dec-bvvrz6"
kind = "decision"
title = "A free-text plan intent is refused with the command that records it"
created = "2026-12-01"
links = ["implements:int-tj5tjn"]
paths = ["crates/ktesio-guard/src/lib.rs"]
tags = ["plan"]
+++

Plan trims `intent`. When it is not id-shaped (one word with a record kind's prefix and a dash, as `int-abc`), the refusal holds `ktb record intent --title '<text>' < /dev/null`: the text on one line, single-quoted for a POSIX shell, stdin closed so an agent's open pipe never stalls it. An id-shaped value no record has keeps the old message. Why: an agent wrote its goal there and had to work out the record step alone; the same text reaches CLI and MCP replies. Not chosen: keeping the text as an unlinked slice goal. No record supports it, a mistyped id would turn into a goal without a word, and an intent that looks set but links nothing weakens the link from commits to checks; an empty intent already covers unlinked work.
