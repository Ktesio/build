+++
id = "dec-wsnn7d"
kind = "decision"
title = "Docs site: Zola builds docs/, hosted on Cloudflare Pages, in the Ledger brand"
created = "2026-11-29"
supersedes = ["dec-k9jye2"]
paths = ["docs/**", ".github/workflows/docs.yml"]
tags = ["docs"]
subject = "docs-site"
+++

Zola is the static site generator that builds the docs and the home page from `docs/`, and the documentation website is hosted on Cloudflare Pages at build.ktesio.dev. That stays, but the old page budget (system fonts, inline JS only, 60 KB) and the "Kiln" brand are dropped: the owner chose on 29 November 2026 to let the site use web fonts and real JavaScript and picked the "Ledger" direction over "Signal" and "Manual". Why: the site undersold the product, and the budget ruled out the type, search and theme switch a docs site needs.

Ledger: warm paper and ink, serif headlines (Newsreader), IBM Plex Sans for text and IBM Plex Mono for code and figures, one ledger-green accent that also means "passed", red only for "failed". The mark is a K over a double rule, the accountant's total line. A session is drawn as a receipt: itemised rows, a single rule, a double-ruled total. Light and dark themes follow the OS; a control overrides it and the choice is stored in the browser.

What still holds: Zola with a pinned version, pages as plain Markdown with YAML front matter under `docs/content/docs/` (no shortcodes there, so they read on GitHub), a build that fails on a broken internal link, no trackers, and no request to any other origin: fonts, scripts and the search index are served from the site itself. Every page reads and navigates with JavaScript off; scripts only add the theme control, search, copy buttons and the animated receipt.

Scripts are files under `/js/`, never inline, so the policy in `docs/static/_headers` is `script-src 'self'`. Page weight is still a checked number: `docs/check.sh` holds the ceilings for fonts, scripts and styles and the `docs` workflow runs it. Docs URLs stay flat (`/docs/<slug>/`); the sidebar groups pages by `extra.group` and orders them by `weight`.
