+++
id = "dec-7pp0y4"
kind = "decision"
title = "Budget the rendered pack and reserve the task and applicable controls first"
created = "2026-12-19"
links = ["implements:int-mgrbch", "depends_on:dec-w6ypy2", "depends_on:dec-dzf49q"]
paths = ["crates/ktesio-context/src/lib.rs", "crates/ktesio-cli/tests/pack_boundaries.rs"]
tags = ["pack"]
+++

Count UTF-8 bytes for the header, one heading with its newlines per included section, and each chosen item. Round the combined estimate up once. A flat allowance let seven headings overrun the budget. Rounding each part separately can reject an exact fit.

Reserve the task summary and the id and title of each global control and each control covering a file in scope. Use the existing priority order to add details. When the minimum cannot fit, report its token count as a usage error. An id and title keep the rule identifiable even in the existing 50-token pack.

Show a full record once, under Task when it is the task. Keep the repo decision summary alongside its full details when both fit. A format prefix on the cache key retires packs built with the old allowance under the same version.

In the seven-section CLI fixture the original pack used 138 tokens at a limit of 137. Across all three tiers, fresh and cached, the fixed pack uses 138 tokens (481 bytes) at 138 and 108 (378 bytes) at 137, dropping only the neighbouring module.
