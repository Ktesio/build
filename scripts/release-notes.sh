#!/bin/sh
# Print the CHANGELOG.md section for a version, without its heading: the notes
# of that version's GitHub release. Exits 1 when the section is missing or empty.
# Usage: scripts/release-notes.sh 0.2.0 [CHANGELOG.md]
set -eu
v=${1:?usage: release-notes.sh VERSION [CHANGELOG]}
f=${2:-CHANGELOG.md}
notes=$(awk -v v="$v" '
  index($0, "## [" v "]") == 1 { on = 1; next }
  on && (/^## \[/ || /^\[[^]]+\]: /) { exit }
  on && (seen || /./) { seen = 1; print }
' "$f")
if [ -z "$notes" ]; then
  echo "release-notes.sh: no section for $v in $f" >&2
  exit 1
fi
printf '%s\n' "$notes"
