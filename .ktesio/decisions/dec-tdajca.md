+++
id = "dec-tdajca"
kind = "decision"
title = "Compare record creation and Git changes by UTC day"
created = "2026-12-19"
links = ["implements:int-2txhcz"]
paths = ["crates/ktesio-verify/src/check.rs"]
tags = ["check"]
subject = "check-drift-utc"
+++

Record creation uses the UTC calendar day. Git %cs is a local date, which caused false drift after midnight east of UTC and hid next-day changes west of UTC. Read the committer timestamp with %ct and use the same UTC conversion as record creation. Start the history walk at midnight UTC for the oldest requested day. The comparison remains strictly later by day, including for confirmations.
