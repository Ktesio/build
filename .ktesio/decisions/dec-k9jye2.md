+++
id = "dec-k9jye2"
kind = "decision"
title = "Docs site: Zola in docs/, static pages, Cloudflare Pages"
created = "2026-11-27"
paths = ["docs/**", ".github/workflows/docs.yml"]
tags = ["docs"]
subject = "docs-site"
+++

`docs/` is a Zola site served at build.ktesio.dev: a product home page plus the docs. Zola is one Rust binary with no Node toolchain, builds the whole site in under 100 ms, and fails the build on a broken internal link (`@/docs/<page>.md`), so the `docs` workflow doubles as the link check. Pages stay Markdown with YAML front matter under `docs/content/docs/`, so they still read on GitHub.

The site follows the product's own budget: no web fonts (system and ui-monospace stacks), no external requests, no trackers, one shared CSS file, and only a few hundred bytes of inline JS for copy buttons; everything works with JS off. The home page stays under 60 KB of HTML and CSS uncompressed. Brand is "Kiln": a bonded-brick mark with a red-orange accent, chosen by the owner over Keystone, Blueprint and Proof; the fail colour is kept apart from the accent.

Cloudflare Pages deploys it through the Git integration: main to production on the custom domain, pull requests to previews. Root directory `docs`, build command `./build.sh` (previews build with their own `--base-url` so links stay in the preview), output `public`, `ZOLA_VERSION` pinned to the version CI uses. Security and cache headers live in `docs/static/_headers`.
