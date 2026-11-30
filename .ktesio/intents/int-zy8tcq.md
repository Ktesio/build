+++
id = "int-zy8tcq"
kind = "intent"
title = "The site wears the Ledger brand in light and dark"
created = "2026-11-29"
links = ["implements:dec-wsnn7d"]
paths = ["docs/**"]
tags = ["docs"]
+++

Every page of build.ktesio.dev gets the Ledger look: paper and ink, Newsreader and IBM Plex, a new mark, and a theme the reader can switch. For anyone landing on the site, who today sees a page that looks like every other dev tool.

Out of scope: page copy and docs structure (their own intents), the install scripts and `install.md`.

ac1: `cd docs && zola build` passes, and `sh docs/check.sh` finds no font, script, style or image loaded from another origin in `docs/public/`.
ac2: fonts are woff2 files under `docs/static/fonts/` with their OFL texts beside them; a page preloads at most two, and each preload URL equals its `@font-face` URL.
ac3: built pages hold no inline `<script>`, and `docs/static/_headers` sends `script-src 'self'` and `font-src 'self'`.
ac4: a control in the header switches light, dark and system; the choice survives a reload; with JavaScript off the page follows the OS setting.
ac5: code blocks follow the chosen theme: no `<pre>` in `docs/public/` carries an inline `color-scheme`.
ac6: the footer has a "Ktesio" column linking to ktesio.dev's legal and privacy pages and the line "Ktesio Build, a Ktesio project."
ac7: `docs/static/logo.svg`, `favicon.svg`, `og.png` and the 404 page carry the new mark, and no template or stylesheet names the brick mark.
ac8: `sh docs/check.sh` fails when fonts, scripts or styles pass the ceilings it states.
