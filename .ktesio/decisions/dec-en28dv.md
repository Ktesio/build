+++
id = "dec-en28dv"
kind = "decision"
title = "build.ktesio.dev has no legal or privacy pages of its own: the footer links to ktesio.dev's"
created = "2026-11-29"
links = ["depends_on:dec-wsnn7d"]
paths = ["docs/templates/partials/footer.html", "docs/config.toml"]
tags = ["docs"]
subject = "docs-site-legal"
+++

build.ktesio.dev carries no company details or privacy statement of its own: the footer's "Ktesio" column links to ktesio.dev's `/legal/` and `/privacy/`, and the bottom line says "Ktesio Build, a Ktesio project." with Ktesio linking to ktesio.dev, as hekma.ktesio.dev and bite.ktesio.dev do. The URLs live in `[extra]` of `docs/config.toml` as `dev_home_url`, `legal_url` and `privacy_url`.

This restores `dec-kth9ex`, which the owner decided on 28 November 2026 (#46) and a later merge (#60) dropped together with the footer column. Why: one place for Ktesio's legal and privacy text, so a change to it never has to be copied into each project's repo. No trademark or company lines in the footer: those belong on ktesio.dev/legal/.
