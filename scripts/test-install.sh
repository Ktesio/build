#!/bin/sh
# Tests docs/static/install.sh against a fake release on disk (file:// URLs) and
# stand-in brew and cargo commands. No network. Run: sh scripts/test-install.sh [shell]
set -eu
sh=${1:-sh}
script=$(cd "$(dirname "$0")/.." && pwd)/docs/static/install.sh
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fails=0

case $(uname -s)-$(uname -m) in
  Linux-x86_64) t=x86_64-unknown-linux-gnu ;;
  Linux-aarch64) t=aarch64-unknown-linux-gnu ;;
  Darwin-*) t=aarch64-apple-darwin ;;
  *) echo "skip: no release target for $(uname -s) $(uname -m)"; exit 0 ;;
esac
if [ "$(uname -s)-$(uname -m)" = Darwin-x86_64 ] && [ "$(sysctl -n sysctl.proc_translated 2>/dev/null)" != 1 ]; then
  t=x86_64-apple-darwin
fi

# A release v9.9.9 whose ktb prints its version.
v=v9.9.9
name=ktb-$v-$t
mkdir -p "$work/rel/$v/$name" "$work/fake"
printf '#!/bin/sh\necho "ktb 9.9.9"\n' > "$work/rel/$v/$name/ktb"
chmod 755 "$work/rel/$v/$name/ktb"
(cd "$work/rel/$v" && tar -czf "$name.tar.gz" "$name" && rm -r "$name")
sum=$(cd "$work/rel/$v" && { sha256sum "$name.tar.gz" 2>/dev/null || shasum -a 256 "$name.tar.gz"; })
echo "$sum" > "$work/rel/$v/SHA256SUMS"

# Stand-in cargo and brew that log their arguments.
for c in cargo brew; do
  printf '#!/bin/sh\necho "%s $*" >> "%s/calls"\n' "$c" "$work" > "$work/fake/$c"
  chmod 755 "$work/fake/$c"
done
# Build a deterministic base PATH without gh (Ubuntu runners ship /usr/bin/gh).
mkdir -p "$work/sysbin"
for cmd in sh dash bash awk cat chmod cmp cp curl cut dirname env getconf grep gzip head ln mkdir mktemp mv openssl printf pwd readlink rm sed sha256sum shasum sysctl tar tr uname wget; do
  for d in /usr/bin /bin /usr/sbin; do
    if [ -x "$d/$cmd" ] && [ ! -e "$work/sysbin/$cmd" ]; then
      ln -s "$d/$cmd" "$work/sysbin/$cmd"
    fi
  done
done
base_path=$work/sysbin

# run NAME EXPECT_EXIT PATH [VAR=VALUE..] -- ARGS..
run() {
  label=$1 want=$2 path=$3
  shift 3
  : > "$work/calls"
  rm -rf "${work:?}/home"
  mkdir -p "$work/home"
  set +e
  env -i HOME="$work/home" PATH="$path" KTB_DOWNLOAD_URL="file://$work/rel" "$@" > "$work/out" 2>&1
  got=$?
  set -e
  if [ "$got" = "$want" ]; then
    echo "ok   $label"
  else
    echo "FAIL $label: exit $got, wanted $want"
    sed 's/^/     /' "$work/out"
    fails=$((fails + 1))
  fi
}
expect() { # expect LABEL FILE PATTERN
  if grep -q -- "$3" "$2"; then echo "ok   $1"; else
    echo "FAIL $1: no '$3' in $2"
    sed 's/^/     /' "$2"
    fails=$((fails + 1))
  fi
}

# int-ahe0w9#ac1: fresh installs and reruns still work outside managed paths.
run "binary install" 0 "$base_path" KTB_VERSION=$v "$sh" "$script" --method binary
expect "binary is in ~/.local/bin and runs" "$work/out" "installed ktb 9.9.9 at $work/home/.local/bin/ktb"
expect "PATH hint" "$work/out" "is not on your PATH"

run "--dir and version without v" 0 "$base_path" "$sh" "$script" --method binary --version 9.9.9 --dir "$work/home/bin"
expect "installed to --dir" "$work/out" "at $work/home/bin/ktb"

run "auto picks the binary" 0 "$base_path" KTB_VERSION=$v "$sh" "$script"
expect "auto installed" "$work/out" "installed ktb 9.9.9"

cp "$work/rel/$v/SHA256SUMS" "$work/sums"
echo "0000000000000000000000000000000000000000000000000000000000000000  $name.tar.gz" > "$work/rel/$v/SHA256SUMS"
run "checksum mismatch stops" 1 "$base_path" KTB_VERSION=$v "$sh" "$script" --method binary
expect "mismatch reported" "$work/out" "checksum mismatch"
if [ -e "$work/home/.local/bin/ktb" ]; then
  echo "FAIL binary installed despite mismatch"
  fails=$((fails + 1))
else
  echo "ok   nothing installed on mismatch"
fi
cp "$work/sums" "$work/rel/$v/SHA256SUMS"

run "missing release falls back to cargo" 0 "$work/fake:$base_path" KTB_VERSION=v0.0.0 "$sh" "$script"
expect "cargo got the pinned version" "$work/calls" "cargo install --locked ktesio-build --version 0.0.0"

run "no release and no cargo fails" 1 "$base_path" KTB_VERSION=v0.0.0 "$sh" "$script"
expect "rustup hint" "$work/out" "rustup.rs"

run "--method cargo" 0 "$work/fake:$base_path" "$sh" "$script" --method cargo
expect "cargo install" "$work/calls" "cargo install --locked ktesio-build$"

# An existing brew install is upgraded with brew.
mkdir -p "$work/brew/Cellar/ktb/1.0/bin" "$work/brew/bin"
cp "$work/fake/cargo" "$work/brew/Cellar/ktb/1.0/bin/ktb"
ln -s ../Cellar/ktb/1.0/bin/ktb "$work/brew/bin/ktb"
run "existing brew install" 0 "$work/brew/bin:$work/fake:$base_path" "$sh" "$script"
expect "brew upgrade" "$work/calls" "brew upgrade ktesio/tap/ktb"

# An existing standalone binary is replaced where it is.
mkdir -p "$work/opt"
cp "$work/fake/cargo" "$work/opt/ktb"
run "existing binary replaced in place" 0 "$work/opt:$base_path" KTB_VERSION=$v "$sh" "$script"
expect "replaced in place" "$work/out" "at $work/opt/ktb"

# Similar folder names outside the configured data directory are ordinary installs.
owned="$work/tools-extra/installs/bin"
mkdir -p "$owned"
cp "$work/fake/cargo" "$owned/ktb"
run "standalone outside mise" 0 "$owned:$base_path" MISE_DATA_DIR="$work/tools" KTB_VERSION=$v "$sh" "$script"
expect "standalone upgraded" "$work/out" "installed ktb 9.9.9 at $owned/ktb"

# int-ahe0w9#ac1: a writable pin or shim is not a standalone binary.
data="$work/tool data"
# Log any attempt to look up the latest release, probe brew or download a file.
cp "$work/fake/cargo" "$work/fake/curl"
cp "$work/fake/cargo" "$work/fake/wget"
managed() {
  bin=$1 hint=$2
  shift 2
  mkdir -p "$bin"
  if [ ! -L "$bin/ktb" ]; then cp "$work/fake/cargo" "$bin/ktb"; fi
  run "refuse $bin" 1 "$bin:$work/fake:$base_path" MISE_DATA_DIR="$data/" "$sh" "$script" "$@"
  expect "update hint" "$work/out" "$hint"
  if [ -s "$work/calls" ] || ! cmp -s "$work/fake/cargo" "$bin/ktb"; then
    echo "FAIL downloaded, ran a command or replaced $bin/ktb"
    fails=$((fails + 1))
  fi
}
pin="$work/mise/installs/github-ktesio-build/1.0"
managed "$pin" "mise install" --version "$v"
mkdir -p "$work/mise/shims"
ln -s "$work/fake/cargo" "$work/mise/shims/ktb"
managed "$work/mise/shims" "mise install"
managed "$data/installs/cargo-ktesio-build/1.0/bin" "mise install"
managed "$data/shims" "mise install"
managed "$work/other/shims" "version manager"
mkdir -p "$work/links"
ln -s ../mise/installs/github-ktesio-build/1.0/ktb "$work/links/ktb"
managed "$work/links" "mise install"
ln -s "$data" "$work/alias"
managed "$work/alias/installs/ktb/1.0" "mise install"

# An explicit destination can point into a pin even when ktb isn't on PATH.
managed_dir() {
  run "refuse --dir $1" 1 "$work/fake:$base_path" KTB_VERSION=$v "$sh" "$script" --method binary --dir "$1"
  expect "managed destination hint" "$work/out" "$2"
  if [ -s "$work/calls" ] || ! cmp -s "$work/fake/cargo" "$1/ktb"; then
    echo "FAIL downloaded or replaced a managed destination"
    fails=$((fails + 1))
  fi
}
managed_dir "$pin" "mise install"

# int-ahe0w9#ac1: resolving ktb itself skips the shims directory entirely.
ln -s "$work/mise/shims" "$work/bin-alias"
managed "$work/bin-alias" "mise install"
managed_dir "$work/bin-alias/" "mise install"
mkdir -p "$work/external/shims"
ln -s "$work/fake/cargo" "$work/external/shims/ktb"
managed "$work/external/shims/" "version manager"
managed_dir "$work/external/shims/" "version manager"

run "unknown option" 1 "$base_path" "$sh" "$script" --nope

# int-tgaz61#ac2: optional gh attestation verify and --require-provenance / KTB_REQUIRE_PROVENANCE=1.
run "--require-provenance without gh fails closed" 1 "$base_path" KTB_VERSION=$v "$sh" "$script" --method binary --require-provenance
expect "missing gh diagnostic" "$work/out" "gh CLI is required"
if [ -e "$work/home/.local/bin/ktb" ]; then
  echo "FAIL binary installed despite --require-provenance without gh"
  fails=$((fails + 1))
else
  echo "ok   nothing installed on --require-provenance without gh"
fi

run "KTB_REQUIRE_PROVENANCE=1 without gh fails closed" 1 "$base_path" KTB_VERSION=$v KTB_REQUIRE_PROVENANCE=1 "$sh" "$script" --method binary
expect "env require-provenance diagnostic" "$work/out" "gh CLI is required"

mkdir -p "$work/gh-ok" "$work/gh-fail"
printf '{"bundle":true}\n' > "$work/rel/$v/provenance.jsonl"
printf '#!/bin/sh\necho "gh $*" >> "%s/calls"\nexit 0\n' "$work" > "$work/gh-ok/gh"
chmod 755 "$work/gh-ok/gh"
printf '#!/bin/sh\necho "gh $*" >> "%s/calls"\nexit 1\n' "$work" > "$work/gh-fail/gh"
chmod 755 "$work/gh-fail/gh"

run "gh present and attestation valid installs" 0 "$work/gh-ok:$base_path" KTB_VERSION=$v "$sh" "$script" --method binary --require-provenance
expect "gh attestation verify invoked with policy and bundle" "$work/calls" "gh attestation verify .* --repo Ktesio/build --signer-workflow Ktesio/build/.github/workflows/release.yml --source-ref refs/heads/main --bundle "
expect "provenance success noted" "$work/out" "verified release provenance with gh"
expect "binary installed after gh verify" "$work/out" "installed ktb 9.9.9"

run "gh present and attestation invalid fails closed" 1 "$work/gh-fail:$base_path" KTB_VERSION=$v "$sh" "$script" --method binary
expect "provenance failure diagnostic" "$work/out" "release provenance verification failed"
expect "fallback to tag ref attempted" "$work/calls" "--source-ref refs/tags/$v"
if [ -e "$work/home/.local/bin/ktb" ]; then
  echo "FAIL binary installed despite failed provenance"
  fails=$((fails + 1))
else
  echo "ok   nothing installed on failed provenance"
fi

if [ "$fails" != 0 ]; then
  echo "$fails failed"
  exit 1
fi
echo "all install tests passed ($sh)"
