//! Exercise the offline replay against real local Git history, never a remote.
#![cfg(unix)]

use std::process::Command;

fn check(test: &str) {
    let output = Command::new("python3")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts"))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_ALLOW_PROTOCOL", "file")
        .args(["-c", &format!("{BASE}\n{test}")])
        .arg(env!("CARGO_BIN_EXE_ktb"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

const BASE: &str = r#"
from pathlib import Path
import runpy, subprocess, sys, tempfile, json
bench = runpy.run_path("bench-replay.py")
cases = json.loads(Path("bench-replay.json").read_text())
assert len(cases['history']) == len({row['parent'] for row in cases['history']}) == 20
"#;

/// int-7wrt2w#ac1 unavailable history is an error, never a zero score.
#[test]
fn distinguishes_missing_history_from_a_miss() {
    check(
        r#"
with tempfile.TemporaryDirectory() as tmp:
    subprocess.run(['git', 'init', '-q', tmp], check=True)
    try:
        bench['replay'](Path(tmp), {}, 'off', cases, {'corpus': cases['release']}, {})
    except ValueError as err:
        assert 'unavailable local history' in str(err)
    else:
        raise AssertionError("scored missing history")
"#,
    );
}

/// int-7wrt2w#ac2 partial hits, wins and losses must not cancel out.
#[test]
fn partial_hits_are_not_complete_hits() {
    check(
        r#"
targets = ['one','two']
partial = bench['score'](['one','a','b','c','d','two'], targets)
full = bench['score'](['a','two','one'], targets)
miss = bench['score']([], targets)
rows = [dict(baseline=partial, candidate=full), dict(baseline=full,candidate=miss)]
s = bench['report'](rows, [])['files']
assert s['first']['losses'] == 1
assert s['any5']['baseline'] == 2 and s['any5']['candidate'] == 1
assert s['all5'] == dict(n=2,baseline=1,candidate=1,gains=1,losses=1)
assert all(arm['n'] == 2 for arm in s.values())
"#,
    );
}

/// int-7wrt2w#ac1 int-7wrt2w#ac3 neither answer paths nor future content reach pack.
#[test]
fn query_only_on_the_actual_parent() {
    check(
        r#"
with tempfile.TemporaryDirectory() as tmp:
    base = Path(tmp)
    root = base/'source'
    root.mkdir()
    git = bench['git']
    git(root, 'init', '-q')
    def commit(title):
        git(root, 'add', '-A')
        git(root, '-c', 'user.name=Replay', '-c', 'user.email=test@example.com',
            'commit', '--no-gpg-sign', '-qm', title)
        return git(root, 'rev-parse', 'HEAD')
    file = 'crates/test/src/plain.rs'
    path = root/file
    path.parent.mkdir(parents=True)
    path.write_text('pub fn ordinary() {}\n')
    (root/'ktesio.toml').write_text('[index]\nmodel="off"\n')
    parent = commit('start')
    path.write_text('pub fn xenolamp() {}\n')
    title = 'fix: xenolamp (#2)'
    sha = commit(title)
    row = dict(commit=sha,parent=parent,title=title,q='xenolamp',targets=[file])
    q = bench['history'](root, row)
    for hint in (dict(q=q + ' ' + file), dict(files=[file]), dict(targets=['wrong'])):
        try:
            bench['history'](root, dict(row, **hint))
        except ValueError:
            pass
        else:
            raise AssertionError("accepted answer leakage")
    env = bench['HOLDOUT']['environment'](base/'home','off')
    old = base/'parent'
    bench['checkout'](root, old, parent, env)
    assert 'xenolamp' not in (old/file).read_text()
    assert subprocess.run(['git','cat-file','-e',sha],cwd=old).returncode
    calls = []
    real = subprocess.check_output
    def capture(args, **kw):
        if args[0] == sys.argv[1]:
            calls.append(args[1:])
        return real(args, **kw)
    subprocess.check_output = capture
    packs, _ = bench['probe'](sys.argv[1], old, env, 'off', [(q,[file])], [])
    assert calls == [['sync','--json'], ['pack', q, '--json']], calls
    assert not packs[0]['any5'], packs
"#,
    );
}
