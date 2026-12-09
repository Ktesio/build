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

# The header's theme control: hidden until site.js shows it, so with JavaScript off the page
# follows the OS through color-scheme and light-dark(); theme.js applies a stored choice before
# the first paint, so it survives a reload (int-zy8tcq#ac4).
grep -Eq '<button[^>]*class=["'"'"']?theme[^>]*hidden' "$home" || bad "the header has no theme control hidden until the script shows it"
grep -Eq '<script[^>]*src=["'"'"']?[^"'"'"' >]*theme\.js' "$home" || bad "the home page doesn't load theme.js"
grep -q 'localStorage.getItem("theme")' static/js/theme.js || bad "theme.js doesn't read the stored choice"
grep -q 'localStorage.setItem("theme"' static/js/site.js || bad "site.js doesn't store the choice"
grep -q 'color-scheme: light dark' static/css/site.css && grep -q 'light-dark(' static/css/site.css || bad "site.css must follow the OS with color-scheme: light dark and light-dark()"

# The Ledger mark everywhere, and no trace of the brick (int-zy8tcq#ac7).
mark='M5 2h3v13.5H5z'
for f in static/logo.svg static/favicon.svg static/og.html public/404.html "$home"; do
  grep -qF "$mark" "$f" || bad "$f doesn't carry the mark"
done
if grep -rqi 'brick' templates static/css; then
  bad "a template or stylesheet still names the brick mark"
fi

# How it works stays a short tour with its step headings (int-m5qfma#ac2).
hiw=content/docs/how-it-works.md
words=$(awk '/^---$/{c++; next} c>=2' "$hiw" | wc -w | tr -d ' ')
[ "$words" -lt 1500 ] || bad "$hiw has $words words; the limit is 1,500"
for h in "Plan" "Guard: the cost of being wrong" "Verify" "Run headless" "Run a goal" "At the cap" "Settle and check" "What's left and what's next" "Import from BMAD or SpecKit"; do
  grep -Eq "^#+ $h\$" "$hiw" || bad "$hiw has no heading '$h'"
done

# One topic per page; the old learning page redirects (int-m5qfma#ac3).
for p in routing planning verification run status budgets teams migrate hosts cli; do
  [ -f "content/docs/$p.md" ] || bad "content/docs/$p.md is missing"
done
[ ! -f content/docs/learning.md ] || bad "content/docs/learning.md should be gone"
grep -q '^/docs/learning/ /docs/routing/ 301' static/_redirects || bad "static/_redirects doesn't send /docs/learning/ to /docs/routing/"
grep -q '<title>Redirect</title>' public/docs/learning/index.html 2>/dev/null || bad "no alias page at /docs/learning/"

# The figures and names the docs share (int-m5qfma#ac7).
grep -q 'hit@1 ≥ 62%' content/docs/search.md || bad "search.md doesn't state the recall floor as hit@1 ≥ 62%"
grep -q 'plan, guard, run, settle' ../README.md || bad "README doesn't name the steps 'plan, guard, run, settle'"
grep -q 'plan, guard, run, settle' "$hiw" || bad "$hiw doesn't name the steps 'plan, guard, run, settle'"
grep -qi 'Plan, guard, run, settle' "$home" || bad "the home page doesn't name the steps 'plan, guard, run, settle'"
for f in content/docs/*.md; do
  b=${f##*/}; b=${b%.md}
  [ "$b" = _index ] && continue
  grep -q "build.ktesio.dev/docs/$b/" ../README.md || bad "README's docs table doesn't list docs/$b"
done

# Every command and config table is described outside code blocks, so the search index has it (int-m5qfma#ac8).
prose() { awk '/^```/{f=!f; next} !f' "$1"; }
for c in $(grep -oE '^  ktb [a-z-]+' ../crates/ktesio-cli/src/help.txt | awk '{print $2}' | sort -u); do
  prose content/docs/cli.md | grep -Eq "ktb $c([^a-z-]|\$)|\`$c\`" || bad "cli.md doesn't describe ktb $c outside a code block"
done
for t in index verify guard budgets team run check tiers trackers status; do
  prose content/docs/configuration.md | grep -Eq "\[\[?$t\]\]?|\[\[?[a-z]+\.$t" || bad "configuration.md has no [$t] section"
done

# The home page: its h1, its sections in order, and no figure typed into the template (int-gyzqec#ac1, int-gyzqec#ac2).
grep -q '<h1>The second feature should cost less than the first.</h1>' "$home" || bad "the home page's h1 changed"
order=$(grep -Eo '<section[^>]*[[:space:]]id="?[a-z]+' "$home" | sed -E 's/.*id="?//' | tr '\n' ' ')
[ "$order" = "why run memory budget done teams overhead benchmarks start " ] || bad "home sections are '$order', not why run memory budget done teams overhead benchmarks start"
grep -q 'load_data(path="data/facts.toml")' templates/index.html || bad "the home template doesn't read data/facts.toml"
if sed 's/{[{%][^}]*[}%]}//g' templates/index.html | grep -Eq '\$[0-9]|[0-9]+ ?ms\b'; then
  bad "templates/index.html types a cost or a time; put it in data/facts.toml"
fi

# The home page reads with JavaScript off: the run sheet is complete in the HTML and its play
# button stays hidden until home.js shows it (int-gyzqec#ac3).
grep -Eq '<button[^>]*class=["'"'"']?play[^>]*hidden' "$home" || bad "the run sheet's play button isn't hidden without JavaScript"
[ "$(grep -o 'class="\{0,1\}s-row' "$home" | wc -l | tr -d ' ')" -ge 4 ] || bad "the run sheet's rows are missing from the HTML"

# Where it loses, and how much one sample says (int-gyzqec#ac4); no unsourced multiplier (int-gyzqec#ac5).
text=$(sed 's/<[^>]*>/ /g' "$home")
echo "$text" | grep -q 'On small repos, plain Claude Code is cheaper' || bad "the home page doesn't say plain Claude Code is cheaper on small repos"
echo "$text" | grep -qi 'one sample per flow' || bad "the home page doesn't say the comparison is one sample per flow"
if echo "$text" | grep -Eq '[0-9](\.[0-9]+)? ?(×|x (faster|cheaper|fewer|less|more))'; then
  bad "the home page states a multiplier; give the figures and their benchmark instead"
fi

# For teams: its own page, linked from the header, covering the team topics (int-gyzqec#ac6).
[ -f public/teams/index.html ] || bad "/teams/ is missing"
grep -q 'href="\{0,1\}/teams/' "$home" || bad "the header doesn't link /teams/"
teams=$(sed 's/<[^>]*>/ /g' public/teams/index.html)
for w in "records" "ktesio.toml" "pin" "routing" "cap" "ktb report"; do
  echo "$teams" | grep -qi "$w" || bad "/teams/ doesn't cover '$w'"
done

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
