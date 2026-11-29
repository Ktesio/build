+++
id = "dec-kth9ex"
kind = "decision"
title = "build.ktesio.dev has no legal or privacy pages of its own: the footer links to ktesio.dev's"
created = "2026-11-29"
links = ["depends_on:dec-k9jye2"]
paths = ["docs/templates/base.html", "docs/config.toml"]
tags = ["docs"]
subject = "docs-site-legal"
+++

build.ktesio.dev is a Ktesio project site, like hekma.ktesio.dev and bite.ktesio.dev, so it carries no company details or privacy statement of its own. ktesio.dev's `/legal/` (company details) and `/privacy/` are written to cover the project sites that link to them, and name build.ktesio.dev among them from the companion change in Ktesio/ktesio.dev. The footer's "Ktesio" column links to both, and the bottom line says "Ktesio Build, a Ktesio project." with Ktesio linking to ktesio.dev, as the other project sites' footers do. The URLs live in `[extra]` of `docs/config.toml` under the same keys those sites use (`dev_home_url`, `legal_url`, `privacy_url`).

The links are plain and leave the site's rules intact: no external requests, no script. No trademark or company lines in the footer, as on the other project sites: those belong on ktesio.dev/legal/. Why: one place for Ktesio's legal and privacy text, so a change to it never has to be copied into each project's repo. The owner decided on 28 November 2026 to keep the site in this repo and align its footer with the others.
