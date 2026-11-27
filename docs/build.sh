#!/bin/sh
# Cloudflare Pages build command for build.ktesio.dev (root directory: docs).
# Production (main) builds for the custom domain; previews build for their own
# *.pages.dev URL so links stay inside the preview.
set -eu
if [ "${CF_PAGES_BRANCH:-main}" = main ]; then
  exec zola build
fi
exec zola build --base-url "$CF_PAGES_URL"
