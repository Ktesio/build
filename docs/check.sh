#!/bin/sh
# Checks on the built site. Run from docs/ after `zola build`: sh check.sh
# The docs workflow runs it; each check names the rule or acceptance check it holds.
set -eu
cd "$(dirname "$0")"
[ -d public ] || { echo "check: no public/ here: run zola build first" >&2; exit 2; }

fail=0
bad() { echo "check: $1" >&2; fail=1; }

# Zola writes a redirect stub for each alias; those are not our pages.
pages=$(grep -rL '<title>Redirect</title>' --include='*.html' public || true)

# Nothing is loaded from another origin (dec-wsnn7d, int-zy8tcq#ac1).
# Links to other sites are fine; scripts, styles, fonts, images and frames are not.
for f in $pages; do
  if grep -Eio "<(script|img|source|iframe|video|audio|embed|object|track|input)[^>]*[[:space:]](src|srcset|data|poster)=[\"']?(https?:)?//[^\"' >]*" "$f" | grep -q .; then
    bad "$f loads a script, image or frame from another origin"
  fi
  if grep -Eio "<link[^>]*>" "$f" | grep -Ei "rel=[\"']?[^\"'>]*(stylesheet|preload|modulepreload|icon)" | grep -Eiq "href=[\"']?(https?:)?//"; then
    bad "$f loads a stylesheet, font or icon from another origin"
  fi
  # url() and @import in a page's own <style> blocks and style attributes, the @font-face rules included.
  if grep -Eiq "url\([\"']?(https?:)?//|@import" "$f"; then
    bad "$f has a url() or @import that loads from another origin"
  fi
done
if grep -rEiq "url\([\"']?(https?:)?//|@import" public/css 2>/dev/null; then
  bad "a stylesheet in public/css loads from another origin or uses @import"
fi

# Scripts are files, never inline: the policy is script-src 'self' (int-zy8tcq#ac3).
# That rules out inline event handlers too: the policy blocks them without a word.
for f in $pages; do
  if grep -Eio '<script[^>]*>' "$f" | grep -Eviq '[[:space:]]src='; then
    bad "$f has an inline <script>"
  fi
  if grep -Eiq '<[a-z][^>]*[[:space:]]on[a-z]+=' "$f"; then
    bad "$f has an inline event handler (on...=)"
  fi
done
grep -q "script-src 'self';" static/_headers || bad "static/_headers must send script-src 'self'"
grep -q "font-src 'self';" static/_headers || bad "static/_headers must send font-src 'self'"

# At most two font preloads, each the same URL as its @font-face rule (int-zy8tcq#ac2).
home=public/index.html
preloads=$(grep -Eo '<link[^>]*rel=["'"'"']?preload[^>]*>' "$home" | grep 'as=["'"'"']\{0,1\}font' | grep -Eo 'href=["'"'"']?[^"'"'"' >]+' | sed -E 's/^href=["'"'"']?//' || true)
n=$(printf '%s\n' "$preloads" | grep -c . || true)
[ "$n" -le 2 ] || bad "$home preloads $n fonts; the limit is 2"
for u in $preloads; do
  grep -qF "url(\"$u\")" "$home" || grep -qF "url($u)" "$home" || bad "preloaded font $u has no @font-face rule with the same URL"
done
for f in static/fonts/*.woff2; do [ -f "$f" ] || bad "no woff2 files in static/fonts"; done
[ -f static/fonts/OFL-IBM-Plex.txt ] && [ -f static/fonts/OFL-Newsreader.txt ] || bad "the fonts' OFL texts are missing from static/fonts"

# Code blocks follow the theme control, not only the OS (int-zy8tcq#ac5).
if grep -rEq '<pre[^>]*color-scheme' --include='*.html' public; then
  bad "a <pre> carries an inline color-scheme: set add_color_scheme = false"
fi

# The footer links to ktesio.dev's legal and privacy pages (dec-en28dv, int-zy8tcq#ac6).
grep -q 'Ktesio Build, a <a href=[^>]*ktesio.dev[^>]*>Ktesio</a> project' "$home" || bad "the footer line 'Ktesio Build, a Ktesio project.' is missing"
grep -q 'ktesio.dev/legal/' "$home" && grep -q 'ktesio.dev/privacy/' "$home" || bad "the footer's Legal and Privacy links are missing"

# Every docs page sits in a sidebar group and has a weight; the pager follows both (int-m5qfma#ac1).
for f in content/docs/*.md; do
  [ "${f##*/}" = _index.md ] && continue
  grep -q '^weight: ' "$f" || bad "$f has no weight"
  grep -Eq '^  group: "(start|concepts|guides|reference|internals)"' "$f" || bad "$f has no extra.group (start, concepts, guides, reference or internals)"
done

# Docs pages are plain Markdown, so they read on GitHub: no Zola shortcodes (int-m5qfma#ac6).
if grep -rnE '\{\{[%<]|\{\{ *[A-Za-z_][A-Za-z0-9_]* *\(|\{%' content/docs; then
  bad "a docs page uses a Zola shortcode or template tag"
fi

# The search dialog needs the index Zola builds (int-m5qfma#ac5).
[ -f public/search_index.en.json ] || bad "public/search_index.en.json is missing: build_search_index must be on"

# Page weight: uncompressed totals, in bytes (dec-famxeh, int-zy8tcq#ac8).
# Each ceiling sits about 15% above what the site weighed on 2026-11-30 (fonts 322,168, scripts 9,882,
# styles 40,468). Raise one on purpose, in the PR that needs it.
FONTS_MAX=370000
JS_MAX=11400
CSS_MAX=46500
total() { cat "$@" 2>/dev/null | wc -c | tr -d ' '; }
fonts=$(total public/fonts/*.woff2)
js=$(total public/js/*.js)
css=$(total public/css/*.css)
[ "$fonts" -le "$FONTS_MAX" ] || bad "fonts weigh $fonts bytes; the ceiling is $FONTS_MAX"
[ "$js" -le "$JS_MAX" ] || bad "scripts weigh $js bytes; the ceiling is $JS_MAX"
[ "$css" -le "$CSS_MAX" ] || bad "styles weigh $css bytes; the ceiling is $CSS_MAX"

[ "$fail" -eq 0 ] || exit 1
echo "check: ok (fonts $fonts, scripts $js, styles $css bytes)"
