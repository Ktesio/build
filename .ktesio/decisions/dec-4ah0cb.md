+++
id = "dec-4ah0cb"
kind = "decision"
title = "Fonts are the publishers' own woff2 subsets, unmodified"
created = "2026-11-29"
links = ["depends_on:dec-wsnn7d"]
paths = ["docs/static/fonts/**"]
tags = ["docs"]
subject = "font-files-ibm-own-split-woff2"
+++

The site serves IBM's own split woff2 files for IBM Plex Sans and IBM Plex Mono (the Latin1 and Pi subsets from the `@ibm/plex-sans` and `@ibm/plex-mono` packages) and Fontsource's Latin variable files for Newsreader, byte for byte as published, with each family's OFL text beside them. The owner approved this with the redesign plan on 29 November 2026. Why: IBM Plex reserves the font name "Plex" for unmodified copies, so we don't subset or rebuild the files ourselves; the Pi subset carries the arrows and check mark the pages use.
