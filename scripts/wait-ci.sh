#!/bin/sh
# Waits for the verdict of the `ci` workflow on one commit of main: exit 0 when
# it is green, 1 when it is not or none comes. release.yml runs this before it
# publishes (dec-9ffe82). Needs `gh` and a token that can read Actions.
#   sh scripts/wait-ci.sh SHA
set -eu
sha=${1:?usage: sh scripts/wait-ci.sh SHA}
poll=${WAIT_CI_POLL:-20}      # seconds between two looks
limit=${WAIT_CI_LIMIT:-2700}  # seconds to wait for the verdict
start=${WAIT_CI_START:-300}   # seconds to wait for the run to appear

fail() {
  echo "::error title=Not published::$*"
  exit 1
}

waited=0 last=
while :; do
  # The run of the push to main; a pull request's run was on another commit.
  # "none" when there is no such run, "unknown" when GitHub gave no answer.
  said=$(gh run list --workflow ci.yml --event push --commit "$sha" --limit 1 \
    --json status,conclusion,url \
    --jq '.[0] // {} | [.status // "none", .conclusion // "", .url // ""] | join(" ")') || said=unknown
  case $said in
    "completed success "*)
      echo "ci is green on $sha: ${said##* }"
      exit 0
      ;;
    "completed "*)
      # A fix is another commit: this job's commit keeps its red run.
      fail "ci ended on $sha without passing: ${said#completed }. If it was a flake, re-run ci, then this job. If main needs a fix, merge it, then start the release workflow on main with Run workflow."
      ;;
    none*)
      [ "$waited" -lt "$start" ] || fail "ci has no run for a push of $sha. A release is made from a commit that was pushed to main."
      ;;
  esac
  [ "$waited" -lt "$limit" ] || fail "ci gave no verdict on $sha in $((limit / 60)) minutes (last: $said). Re-run this job when it has."
  [ "$said" = "$last" ] || echo "waiting for ci on $sha: $said"
  last=$said
  sleep "$poll"
  waited=$((waited + poll))
done
