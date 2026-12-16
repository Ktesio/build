#!/bin/sh
# Installs a published release the way a user does, and updates to it from the
# release before. Run by .github/workflows/release-check.yml after a release:
#   sh scripts/check-release.sh CHANNEL VERSION [PREVIOUS]
# CHANNEL: binary, cargo, brew or mise. Without PREVIOUS only the install is
# checked; mise pins a version, so `ktb update` leaves it alone.
# It installs for the user who runs it: use a CI runner or a container, or set
# HOME to an empty folder (not for brew). Windows: scripts/check-release.ps1.
# CHECK_RELEASE_TREE: a checkout of VERSION's tag, whose smoke.sh tests what was
# installed. Without one, or for a release older than that script, the one here.
set -eu
[ $# -ge 2 ] || {
  echo "usage: sh scripts/check-release.sh binary|cargo|brew|mise VERSION [PREVIOUS]" >&2
  exit 2
}
channel=$1 version=${2#v} prev=${3:-}
prev=${prev#v}
here=$(cd "$(dirname "$0")" && pwd)
smoke=${CHECK_RELEASE_TREE:-$here/..}/scripts/smoke.sh
[ -f "$smoke" ] || smoke=$here/smoke.sh
script=https://build.ktesio.dev/install.sh
export PATH="$HOME/.local/bin:${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" KTESIO_NO_UPDATE_CHECK=1
# brew looks at a tap again only this many seconds after the last time.
export HOMEBREW_AUTO_UPDATE_SECS=1
# GitHub's runner images set these and a user's machine does not. With the first
# the tap stays at the version before, whatever the line above says; with the
# second v0.0.34's `ktb update` fails after it has installed the new version.
unset HOMEBREW_NO_AUTO_UPDATE HOMEBREW_NO_INSTALL_CLEANUP

fail() {
  # The first line is an annotation on the workflow run.
  echo "::error title=Release check: v$version through $channel::$*"
  exit 1
}

# installed: the path of the ktb this channel installed, or nothing.
installed() {
  if [ "$channel" = mise ]; then mise which ktb 2>/dev/null || true; else command -v ktb || true; fi
}

# reach VERSION WHAT CMD..: run CMD until the installed ktb is VERSION, 5 times
# a minute apart: an index or a tap can lag a new release by a few minutes. A
# CMD that installs it and still fails is no lag.
reach() {
  want=$1 what=$2
  shift 2
  echo "== $what"
  n=1
  while :; do
    code=0
    "$@" < /dev/null || code=$?
    hash -r
    bin=$(installed)
    said=nothing
    if [ -n "$bin" ]; then said=$("$bin" --version 2>&1) || said="$bin, which fails: $said"; fi
    if [ "$said" = "ktb $want" ]; then
      [ "$code" = 0 ] || fail "$what: installed $said and then failed with exit $code"
      echo "ok   $what: $said at $bin"
      return
    fi
    [ "$n" -lt 5 ] || fail "$what: exit $code and left $said, not ktb $want"
    echo "try $n: exit $code and left $said, not ktb $want"
    n=$((n + 1))
    sleep "${CHECK_RELEASE_WAIT:-60}"
  done
}

# from_script ARGS..: the install script this site serves.
from_script() {
  curl -fsSL --retry 2 "$script" > "$tmp/install.sh" && sh "$tmp/install.sh" "$@"
}
# The tap as it was when the version before was its latest.
brew_previous() {
  brew tap ktesio/tap
  tap=$(brew --repository ktesio/tap)
  at=$(git -C "$tap" log -1 --format=%H --grep "^ktb $prev\$")
  [ -n "$at" ] || fail "the tap has no commit for $prev"
  git -C "$tap" reset -q --hard "$at"
  HOMEBREW_NO_AUTO_UPDATE=1 brew install ktesio/tap/ktb
}

# Only the exact version installs a pre-release, and the tap has none.
case $version in
  *-*)
    pre=1
    if [ "$channel" = brew ]; then
      echo "skip: v$version is a pre-release"
      exit 0
    fi
    ;;
  *) pre= ;;
esac

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"

if [ -n "$prev" ]; then
  case $channel in
    binary | cargo) reach "$prev" "install v$prev" from_script --method "$channel" --version "v$prev" ;;
    brew) reach "$prev" "install v$prev" brew_previous ;;
    *) fail "$channel has no update to check" ;;
  esac
  reach "$version" "ktb update from v$prev" ktb update
  case $channel in
    binary) rm "$(installed)" ;;
    cargo) cargo uninstall ktesio-build ;;
    brew) brew uninstall --force ktb ;;
  esac
fi

case $channel in
  binary) reach "$version" "install" from_script --method binary ${pre:+--version "v$version"} ;;
  # As the README says it: without --locked.
  cargo) reach "$version" "install" cargo install ktesio-build ${pre:+--version "$version"} ;;
  brew) reach "$version" "install" brew install ktesio/tap/ktb ;;
  # mise checks the archive's attestation.
  mise) reach "$version" "install" mise use -g "github:Ktesio/build@$version" ;;
  *) fail "unknown channel" ;;
esac

bin=$(installed)
echo "== smoke test of $bin with $smoke"
sh "$smoke" "$bin" || fail "the smoke test of the installed ktb fails"
