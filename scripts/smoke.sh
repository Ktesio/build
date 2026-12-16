#!/bin/sh
# Runs the main commands of a built ktb in a throwaway repo: the same steps on
# each release binary before it is uploaded and on every pull request.
#   sh scripts/smoke.sh target/release/ktb
# No network, no model and no host. Needs git. On Windows: scripts/smoke.ps1.
set -eu
[ $# = 1 ] || {
  echo "usage: sh scripts/smoke.sh KTB" >&2
  exit 2
}
ktb=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
work=$(mktemp -d)
pid=
group=
# shellcheck disable=SC2329 # called by the trap
clean() {
  if [ -n "$pid" ]; then kill -9 "$pid" 2>/dev/null || true; fi
  if [ -n "$group" ]; then kill -9 -- "-$group" 2>/dev/null || true; fi
  rm -rf "$work"
}
trap clean EXIT
mkdir -p "$work/home" "$work/repo/src" "$work/bin"
# doctor wants the ktb it runs as to be the one on PATH.
ln -s "$ktb" "$work/bin/ktb"
export HOME="$work/home" KTESIO_HOME="$work/home/ktesio" KTESIO_NO_UPDATE_CHECK=1
export PATH="$work/bin:$PATH" GIT_CONFIG_NOSYSTEM=1
cd "$work/repo"

die() {
  echo "FAIL $1"
  sed 's/^/     /' "$work/out" "$work/err"
  exit 1
}
# run LABEL EXIT TEXT ARGS..: `ktb ARGS` exits EXIT and prints TEXT. Its stdin is
# the caller's.
run() {
  label=$1 want=$2 text=$3
  shift 3
  got=0
  "$ktb" "$@" > "$work/out" 2> "$work/err" || got=$?
  [ "$got" = "$want" ] || die "$label: exit $got, wanted $want"
  grep -qF -- "$text" "$work/out" || die "$label: no '$text' in the reply"
  echo "ok   $label"
}
# field NAME: the first "NAME":"value" of the last reply.
field() { grep -o "\"$1\":\"[^\"]*\"" "$work/out" | head -1 | cut -d'"' -f4; }

git init -q
git config user.email smoke@example.com
git config user.name smoke
printf '[index]\nmodel = "off"\n\n[verify]\ndetect = false\ncommands = ["git grep -q minus -- src/lib.rs"]\n' > ktesio.toml
printf 'pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n' > src/lib.rs

run "--version" 0 "ktb " --version < /dev/null
cat "$work/out"
run "init" 0 '"state":"created"' init --host claude --json < /dev/null
git add -A
git commit -qm start
run "sync" 0 '"files":1,' sync --json < /dev/null
run "record" 0 '"id":"dec-' record decision --title "Sums never overflow" --path src/lib.rs --json <<'J'
The caller checks the range first.
J
dec=$(field id)
run "recall" 0 "$dec" recall --text overflow --json < /dev/null
run "recall by id" 0 "The caller checks" recall "$dec" --full --json < /dev/null
run "plan" 0 '"slice":"slc-' plan --json <<'J'
{"tasks": [{"goal": "Add minus to src/lib.rs", "files": ["src/lib.rs"]}]}
J
task=$(field id)
run "pack" 0 "pub fn add" pack "$task" --json < /dev/null
git add -A
git commit -qm plan --allow-empty
printf '// not yet\n' >> src/lib.rs
run "a failing check" 1 '"pass":false' verify "$task" --commit --json < /dev/null
printf 'pub fn minus(a: i32, b: i32) -> i32 {\n    a - b\n}\n' >> src/lib.rs
run "verify --commit" 0 '"pass":true' verify "$task" --commit --json < /dev/null
git log -1 --format=%B | grep -q "^Ktesio-Task: $task" || die "the commit names no task"
run "status" 0 '"next":{' status --json < /dev/null
run "check" 0 '"ok":true' check --all --json < /dev/null
run "digest" 0 "$task" digest --json < /dev/null
run "doctor" 0 '"ok":true' doctor --json < /dev/null
run "mcp" 0 '"id":2,"result"' mcp <<'J'
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"smoke","version":"1"}}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"status","arguments":{}}}
J

# A signal ends verify and the check it started. Not SIGINT: a shell without
# job control starts a background command with that one ignored.
printf '[index]\nmodel = "off"\n\n[verify]\ndetect = false\ncommands = ["echo $$ > %s/group; sleep 60"]\n' "$work" > ktesio.toml
"$ktb" verify "Wait" --json > "$work/out" 2> "$work/err" < /dev/null &
pid=$!
i=0
while [ ! -s "$work/group" ]; do
  i=$((i + 1))
  [ "$i" -le 60 ] || die "the check never started"
  sleep 1
done
group=$(cat "$work/group")
kill -TERM "$pid"
got=0
wait "$pid" || got=$?
pid=
[ "$got" = 143 ] || die "SIGTERM: exit $got, wanted 143"
i=0
while kill -0 -- "-$group" 2>/dev/null; do
  i=$((i + 1))
  [ "$i" -le 10 ] || die "the check outlived its verify"
  sleep 1
done
group=
echo "ok   SIGTERM ends verify and its check"
echo "smoke test passed"
