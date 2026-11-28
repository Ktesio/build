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
base_path=/usr/bin:/bin
[ -d /usr/sbin ] && base_path=$base_path:/usr/sbin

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

run "unknown option" 1 "$base_path" "$sh" "$script" --nope

if [ "$fails" != 0 ]; then
  echo "$fails failed"
  exit 1
fi
echo "all install tests passed ($sh)"
