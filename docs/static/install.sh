#!/bin/sh
# Install ktb, the Ktesio Build command, on macOS or Linux:
#
#   curl -fsSL https://build.ktesio.dev/install.sh | sh
#
# It leaves shims and mise pins to their version manager. Otherwise it picks:
#   1. the method that installed the ktb already on your PATH, so a re-run upgrades it;
#   2. Homebrew, if you have brew and the tap has a ktb formula;
#   3. the prebuilt binary from GitHub Releases, checked against the release's SHA256SUMS;
#   4. cargo install from crates.io, when no binary fits (musl, glibc < 2.35, no release).
#
# Options, as flags (curl ... | sh -s -- --method cargo) or environment variables:
#   --method brew|binary|cargo  KTB_INSTALL_METHOD      skip detection
#   --version vX.Y.Z            KTB_VERSION             default: the latest release
#   --dir DIR                   KTB_INSTALL_DIR         binary only; default ~/.local/bin
#   --require-provenance        KTB_REQUIRE_PROVENANCE  fail closed if gh is absent
#   KTB_DOWNLOAD_URL  a mirror with <tag>/ktb-<tag>-<target>.tar.gz and <tag>/SHA256SUMS
#
# Windows: irm https://build.ktesio.dev/install.ps1 | iex
#
# Everything is in functions and runs from the last line, so a cut-off download runs nothing.

set -eu

repo=Ktesio/build
formula=https://raw.githubusercontent.com/Ktesio/homebrew-tap/HEAD/Formula/ktb.rb

say() { printf 'ktb: %s\n' "$*" >&2; }
die() {
  say "$*"
  exit 1
}
has() { command -v "$1" >/dev/null 2>&1; }

usage() {
  cat <<'USAGE'
Install ktb, the Ktesio Build command. https://build.ktesio.dev/docs/getting-started/
  --method brew|binary|cargo  KTB_INSTALL_METHOD      skip detection
  --version vX.Y.Z            KTB_VERSION             default: the latest release
  --dir DIR                   KTB_INSTALL_DIR         binary only; default ~/.local/bin
  --require-provenance        KTB_REQUIRE_PROVENANCE  fail closed if gh is absent
USAGE
}

# fetch URL FILE
fetch() {
  if has curl; then
    curl -fsSL --proto '=https,file' --retry 2 -o "$2" "$1"
  else
    wget -q -O "$2" "$1"
  fi
}

# exists URL: true if the URL answers 200 after redirects.
exists() {
  if has curl; then
    curl -fsIL --proto '=https' -o /dev/null "$1"
  else
    wget -q --spider "$1"
  fi
}

# The tag that /releases/latest redirects to. No API call, so no rate limit.
latest() {
  u=https://github.com/$repo/releases/latest
  if has curl; then
    loc=$(curl -fsI -o /dev/null -w '%{redirect_url}' "$u" 2>/dev/null) || return 1
  else
    loc=$(wget -q -S --max-redirect=0 -O /dev/null "$u" 2>&1 | sed -n 's/^ *[Ll]ocation: *//p' | tr -d '\r')
  fi
  case $loc in
    */tag/v*) echo "${loc##*/tag/}" ;;
    *) return 1 ;;
  esac
}

sha256() {
  if has sha256sum; then
    set -- sha256sum "$1"
  elif has shasum; then
    set -- shasum -a 256 "$1"
  elif has openssl; then
    set -- openssl dgst -sha256 -r "$1"
  else
    die "needs sha256sum, shasum or openssl to check the download"
  fi
  "$@" | cut -d' ' -f1
}

# The release target for this machine, or nothing if no prebuilt binary runs here.
target() {
  case $(uname -m) in
    x86_64 | amd64) arch=x86_64 ;;
    arm64 | aarch64) arch=aarch64 ;;
    *) return 0 ;;
  esac
  case $(uname -s) in
    Darwin)
      # An x86_64 shell under Rosetta on Apple silicon: take the native build.
      if [ "$(sysctl -n sysctl.proc_translated 2>/dev/null)" = 1 ]; then arch=aarch64; fi
      echo "$arch-apple-darwin"
      ;;
    Linux)
      # Release binaries link glibc 2.35. musl (Alpine) has no GNU_LIBC_VERSION.
      v=$(getconf GNU_LIBC_VERSION 2>/dev/null) || return 0
      v=${v#glibc }
      major=${v%%.*}
      minor=${v#*.}
      minor=${minor%%.*}
      if [ "$major" -gt 2 ] || { [ "$major" -eq 2 ] && [ "$minor" -ge 35 ]; }; then
        echo "$arch-unknown-linux-gnu"
      fi
      ;;
  esac
}

# A shim can point outside shims, and an ordinary link can point into a pin.
# Check both names without running the shim (which can itself install tools).
check_path() {
  case $1 in
    */mise/installs/* | */mise/shims/* | "$2"/installs/* | "$2"/shims/*)
      die "$1 is managed by mise. Set the version in mise.toml and run mise install."
      ;;
    */shims/ktb) die "$1 is a shim. Update ktb with your version manager." ;;
  esac
}

check_binary() {
  check_path "$1" "$mise_data"
  # Resolve the directory first: an alias can hide shims/ktb, while ktb
  # itself points out of shims to the version manager.
  if parent=$(CDPATH='' cd -P "${1%/*}" 2>/dev/null && pwd -P); then
    check_path "$parent/${1##*/}" "$mise_real"
  fi
  resolved=$(readlink -f "$1" 2>/dev/null || readlink "$1" 2>/dev/null || echo "$1")
  check_path "$resolved" "$mise_real"
}

# How the ktb on PATH was installed, from its resolved path.
current() {
  [ -n "$have" ] || return 0
  case "$have $resolved" in
    */Cellar/*) echo brew ;;
    "${CARGO_HOME:-$HOME/.cargo}/bin/"*) echo cargo ;;
    *) echo binary ;;
  esac
}

install_brew() {
  has brew || die "brew isn't installed"
  say "installing with Homebrew"
  if brew list --formula ktb >/dev/null 2>&1; then
    brew upgrade ktesio/tap/ktb
  else
    brew install ktesio/tap/ktb
  fi
}

install_cargo() {
  has cargo || die "no prebuilt ktb for this machine, and cargo isn't installed. Install Rust from https://rustup.rs, then run this again."
  say "building from crates.io with cargo; this takes a few minutes"
  if [ -n "$version" ]; then
    cargo install --locked ktesio-build --version "${version#v}"
  else
    cargo install --locked ktesio-build
  fi
}

# verify_provenance ARCHIVE TAG BASE_URL LABEL
verify_provenance() {
  archive=$1
  tag=$2
  base_url=$3
  label=$4
  if ! has gh; then
    if [ "$require_provenance" = 1 ]; then
      die "gh CLI is required for --require-provenance (KTB_REQUIRE_PROVENANCE=1). Install https://cli.github.com and retry. Nothing installed."
    fi
    say "verified SHA256SUMS (install gh to also verify release provenance)"
    return 0
  fi
  bundle=$tmp/provenance.jsonl
  if fetch "$base_url/provenance.jsonl" "$bundle" 2>/dev/null; then
    if gh attestation verify "$archive" --repo "$repo" --signer-workflow "$repo/.github/workflows/release.yml" --source-ref refs/heads/main --bundle "$bundle" >/dev/null 2>&1 \
      || gh attestation verify "$archive" --repo "$repo" --signer-workflow "$repo/.github/workflows/release.yml" --source-ref "refs/tags/$tag" --bundle "$bundle" >/dev/null 2>&1; then
      say "verified release provenance with gh"
      return 0
    fi
  else
    if gh attestation verify "$archive" --repo "$repo" --signer-workflow "$repo/.github/workflows/release.yml" --source-ref refs/heads/main >/dev/null 2>&1 \
      || gh attestation verify "$archive" --repo "$repo" --signer-workflow "$repo/.github/workflows/release.yml" --source-ref "refs/tags/$tag" >/dev/null 2>&1; then
      say "verified release provenance with gh"
      return 0
    fi
  fi
  die "release provenance verification failed for $label. Nothing installed."
}

# download TARGET: fetch and check the release archive into $tmp/$name. It runs as an
# `if` condition, where set -e is off, so every step checks its own status. Returns 1
# when the release can't be downloaded, so main can fall back to cargo.
download() {
  v=$version
  if [ -z "$v" ]; then
    v=$(latest) || {
      say "no release to download from github.com/$repo yet"
      return 1
    }
  fi
  name=ktb-$v-$1
  base=${KTB_DOWNLOAD_URL:-https://github.com/$repo/releases/download}/$v
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  say "downloading $name"
  fetch "$base/$name.tar.gz" "$tmp/$name.tar.gz" || {
    say "can't download $base/$name.tar.gz"
    return 1
  }
  fetch "$base/SHA256SUMS" "$tmp/SHA256SUMS" || die "can't download $base/SHA256SUMS"
  want=$(awk -v f="$name.tar.gz" '$2 == f || $2 == "*" f { print $1 }' "$tmp/SHA256SUMS")
  [ -n "$want" ] || die "SHA256SUMS has no line for $name.tar.gz. Nothing installed."
  got=$(sha256 "$tmp/$name.tar.gz")
  [ "$got" = "$want" ] || die "checksum mismatch for $name.tar.gz (expected $want, got $got). Nothing installed."
  verify_provenance "$tmp/$name.tar.gz" "$v" "$base" "$name.tar.gz"
  tar -xzf "$tmp/$name.tar.gz" -C "$tmp" || die "can't unpack $name.tar.gz"
}

place() {
  mkdir -p "$dir"
  # Copy next to the target, then rename over it: atomic, and safe while ktb runs.
  cp "$tmp/$name/ktb" "$dir/.ktb.new"
  chmod 755 "$dir/.ktb.new"
  mv -f "$dir/.ktb.new" "$dir/ktb"
  say "installed $("$dir/ktb" --version 2>/dev/null || echo ktb) at $dir/ktb"
  case ":$PATH:" in
    *":$dir:"*)
      if [ -n "$have" ] && [ "$have" != "$dir/ktb" ]; then say "note: $have comes first on your PATH"; fi
      ;;
    *) say "$dir is not on your PATH. Add it, for example: echo 'export PATH=\"$dir:\$PATH\"' >> ~/.profile" ;;
  esac
}

main() {
  method=${KTB_INSTALL_METHOD:-}
  version=${KTB_VERSION:-}
  dir=${KTB_INSTALL_DIR:-}
  require_provenance=${KTB_REQUIRE_PROVENANCE:-0}
  while [ $# -gt 0 ]; do
    case $1 in
      --method)
        method=${2:?--method needs brew, binary or cargo}
        shift 2
        ;;
      --version)
        version=${2:?--version needs a tag such as v0.1.0}
        shift 2
        ;;
      --dir)
        dir=${2:?--dir needs a directory}
        shift 2
        ;;
      --require-provenance)
        require_provenance=1
        shift
        ;;
      -h | --help)
        usage
        exit 0
        ;;
      *) die "unknown option $1 (try --help)" ;;
    esac
  done
  case $require_provenance in
    1 | true | TRUE | yes | YES) require_provenance=1 ;;
    0 | '' | false | FALSE | no | NO) require_provenance=0 ;;
    *) die "invalid KTB_REQUIRE_PROVENANCE=$require_provenance (use 0 or 1)" ;;
  esac
  case $version in
    '' | v*) ;;
    *) version=v$version ;;
  esac
  case $(uname -s) in
    MINGW* | MSYS* | CYGWIN*) die "on Windows, run this in PowerShell: irm https://build.ktesio.dev/install.ps1 | iex" ;;
  esac
  has curl || has wget || die "needs curl or wget"
  have=$(command -v ktb 2>/dev/null) || have=
  mise_data=${MISE_DATA_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/mise}
  mise_data=${mise_data%/}
  mise_real=$(readlink -f "$mise_data" 2>/dev/null || echo "$mise_data")
  if [ -n "$have" ]; then check_binary "$have"; fi

  t=$(target)
  if [ -z "$method" ]; then
    method=$(current)
    # Brew can't pin a version, and a binary needs a target.
    if [ "$method" = brew ] && [ -n "$version" ]; then method=; fi
    if [ "$method" = binary ] && [ -z "$t" ]; then method=; fi
    if [ -n "$method" ]; then say "found $have, installed with $method: updating it the same way"; fi
    # Replace a standalone binary where it is, when that directory is writable.
    if [ "$method" = binary ] && [ -z "$dir" ] && [ -w "${have%/*}" ]; then dir=${have%/*}; fi
  fi
  dir=${dir:-$HOME/.local/bin}
  if [ -z "$method" ] || [ "$method" = binary ]; then check_binary "$dir/ktb"; fi
  if [ -z "$method" ] && [ -z "$version" ] && has brew && exists "$formula"; then method=brew; fi
  if [ -z "$method" ]; then
    if [ -n "$t" ]; then method=binary; else method=cargo; fi
  fi

  case $method in
    brew) install_brew ;;
    cargo) install_cargo ;;
    binary)
      [ -n "$t" ] || die "no prebuilt binary for $(uname -s) $(uname -m); Linux needs glibc 2.35+. Try --method cargo."
      if download "$t"; then
        place
      else
        say "installing from crates.io instead"
        install_cargo
      fi
      ;;
    *) die "unknown method $method: use brew, binary or cargo" ;;
  esac
  say "done. Next: cd your-repo && ktb init"
}

main "$@"
