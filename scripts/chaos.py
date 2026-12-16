#!/usr/bin/env python3
"""Kills ktb at random moments (kill -9) and checks that nothing broke.

In a generated repo of 400 records (bench_records.py) it runs `sync --full`,
`record` and `plan` in turn and kills each one somewhere between its start and
its usual end. After every kill `ktb status` and `ktb sync` must exit 0, every
record must load, the index must pass SQLite's integrity check, and a record
whose id was printed must be there. At the end no temp file may be left under
.ktesio.

Usage: chaos.py path/to/ktb [--runs N] [--seed S]
120 runs by default. The seed is printed: the same one kills after the same
delays, though the machine's load still moves what ktb is doing then.
Exit: 0 ok, 1 something broke or too few kills landed. Unix only.
"""
import argparse, json, os, random, sqlite3, subprocess, sys, tempfile, time

from bench_records import write_records


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("ktb")
    ap.add_argument("--runs", type=int, default=120)
    ap.add_argument("--seed", type=int, default=None)
    a = ap.parse_args()
    seed = random.randrange(10**6) if a.seed is None else a.seed
    with tempfile.TemporaryDirectory(prefix="ktesio-chaos-", ignore_cleanup_errors=True) as tmp:
        return chaos(os.path.abspath(a.ktb), a.runs, random.Random(seed), seed, tmp)


def chaos(ktb, runs, rng, seed, tmp):
    repo, home = os.path.join(tmp, "repo"), os.path.join(tmp, "home")
    os.makedirs(repo)
    os.makedirs(home)
    env = {**os.environ, "HOME": home, "KTESIO_HOME": home, "KTESIO_NO_UPDATE_CHECK": "1", "KTESIO_APPS_DIR": home,
           "GIT_CONFIG_GLOBAL": os.devnull, "GIT_AUTHOR_NAME": "b", "GIT_AUTHOR_EMAIL": "b@example.com",
           "GIT_COMMITTER_NAME": "b", "GIT_COMMITTER_EMAIL": "b@example.com"}
    cache = os.path.join(repo, ".ktesio", "cache", "index.db")

    def run(*cmd, stdin=""):
        return subprocess.run(cmd, cwd=repo, env=env, input=stdin, capture_output=True, text=True)

    def must(*cmd, stdin=""):
        p = run(*cmd, stdin=stdin)
        if p.returncode != 0:
            sys.exit(f"{' '.join(cmd)} exited {p.returncode}: {p.stderr}")

    def broken():
        """What is wrong in the repo now, or None."""
        for cmd in (["status"], ["sync"]):
            p = run(ktb, *cmd, "--json")
            if p.returncode != 0:
                return f"`ktb {cmd[0]}` exits {p.returncode}: {p.stderr.strip()[:500]}"
            if bad := json.loads(p.stdout).get("invalid"):
                return f"records that no longer load: {', '.join(bad)}"
        db = sqlite3.connect(cache)
        try:
            said = [r[0] for r in db.execute("PRAGMA integrity_check")]
        except sqlite3.DatabaseError as e:
            said = [str(e)]
        finally:
            db.close()
        return None if said == ["ok"] else f"the index is damaged: {said[:3]}"

    must("git", "init", "-q")
    with open(os.path.join(repo, "ktesio.toml"), "w", encoding="utf-8") as f:
        f.write('[index]\nmodel = "off"\n')
    must(ktb, "init", "--host", "claude", "--json")
    write_records(repo)
    must("git", "add", "-A")
    must("git", "commit", "-qm", "records")
    plan = json.dumps({"tasks": [{"goal": f"Change {i}", "files": [f"src/m{i}.rs"]} for i in range(8)]})
    commands = [
        (["sync", "--full"], ""),
        (["record", "decision", "--title", "Written under fire", "--path", "src/m1.rs"], "Why: to be killed.\n" * 50),
        (["plan"], plan),
    ]
    # The shortest of three runs left alone, so most kills land before the end.
    usual = []
    for args, stdin in commands:
        took = []
        for _ in range(3):
            t = time.monotonic()
            must(ktb, *args, "--json", stdin=stdin)
            took.append(time.monotonic() - t)
        usual.append(min(took))

    killed = {args[0]: 0 for args, _ in commands}
    t0 = time.monotonic()
    for i in range(runs):
        (args, stdin), limit = commands[i % 3], usual[i % 3]
        out = open(os.path.join(tmp, "out"), "w+", encoding="utf-8")
        p = subprocess.Popen([ktb, *args, "--json"], cwd=repo, env=env, text=True, stdin=subprocess.PIPE,
                             stdout=out, stderr=subprocess.DEVNULL)
        delay = rng.uniform(0, limit)
        try:
            p.stdin.write(stdin)
            p.stdin.close()
        except BrokenPipeError:
            pass
        time.sleep(delay)
        p.kill()
        killed[args[0]] += p.wait() < 0
        out.seek(0)
        said = out.read()
        out.close()
        why = broken()
        if not why and args[0] == "record" and said.endswith("}\n"):
            path = json.loads(said)["path"]
            why = None if os.path.isfile(os.path.join(repo, path)) else f"it printed {path}, which is not there"
        if why:
            print(f"run {i + 1}: `ktb {' '.join(args[:2])}` killed after {delay * 1000:.0f} ms, seed {seed}: {why}")
            return 1

    left = [os.path.relpath(os.path.join(d, f), repo) for d, _, files in os.walk(os.path.join(repo, ".ktesio"))
            for f in files if ".tmp" in f]
    if left:
        print(f"temp files left, seed {seed}: {', '.join(sorted(left))}")
        return 1
    landed = sum(killed.values())
    print(f"{runs} runs in {time.monotonic() - t0:.0f} s, seed {seed}: {landed} killed before they ended ("
          + ", ".join(f"{n} {name}" for name, n in killed.items()) + "); status, sync, the index and the records are fine")
    if landed * 3 < runs:
        print("under a third of the kills landed: ktb ended first, so this proves little")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
