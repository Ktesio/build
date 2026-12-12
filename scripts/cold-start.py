#!/usr/bin/env python3
"""Cold-start budget: median wall time of `ktb status --json` in a fresh
Ktesio repo must stay under 20 ms. Usage: cold-start.py <path-to-ktesio>

It also times `status` and `recall <id>` in a repo with 400 records and prints
their median CPU time. That line is measured only: nothing fails on it yet.
COLD_START_RUNS sets the runs per command (default 50). Where Python has no
`resource` module (Windows), it skips that line and keeps the 20 ms check."""
import os, statistics, subprocess, sys, tempfile, time

try:
    import resource
except ImportError:
    resource = None

BUDGET_MS, RUNS = 20.0, int(os.environ.get("COLD_START_RUNS") or 50)
RECORDS = 400
WORDS = ("index record verify commit branch slice intent check status recall pack sync cache "
         "model ranking budget review lane task tier host decision lesson folder files git").split()
exe = os.path.abspath(sys.argv[1])
# An instrumented ktb (cargo llvm-cov) writes its profile where this says, not into the test repo.
PROFILE = {k: os.environ[k] for k in ("LLVM_PROFILE_FILE",) if k in os.environ}


def rid(prefix, n):
    """A valid record id: the kind's prefix and six id characters."""
    abc = "0123456789abcdefghjkmnpqrstvwxyz"
    s = ""
    for _ in range(6):
        s, n = abc[n % 32] + s, n // 32
    return f"{prefix}-{s}"


def text(n, words):
    return " ".join(WORDS[(n * 7 + i * 3) % len(WORDS)] for i in range(words))


def put(root, kind, id_, title, front, body):
    path = os.path.join(root, ".ktesio", kind, f"{id_}.md")
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(f'+++\nid = "{id_}"\nkind = "{kind[:-1]}"\ntitle = "{title}"\n'
                f'created = "2026-12-01"\n{front}+++\n\n{body}\n')


def write_records(root):
    """RECORDS records in this repo's mix: 40% intents with three acceptance
    checks, 54% decisions that implement one (every tenth restates the one
    before), 4% assumptions and 2% lessons, each about a kilobyte."""
    n_int, n_asm, n_les = RECORDS * 40 // 100, RECORDS * 4 // 100, RECORDS * 2 // 100
    n_dec = RECORDS - n_int - n_asm - n_les
    ints = [rid("int", 1000 + i) for i in range(n_int)]
    for i, id_ in enumerate(ints):
        acs = "\n".join(f"- ac{a}: {text(i + a, 30)}." for a in (1, 2, 3))
        put(root, "intents", id_, f"Intent {i}: {text(i, 6)}",
            f'paths = ["src/m{i % 40}.rs"]\ntags = ["{WORDS[i % len(WORDS)]}"]\n',
            f"{text(i, 90)}.\n\nOut of scope: {text(i + 1, 20)}.\n\n{acs}")
    decs = [rid("dec", 5000 + i) for i in range(n_dec)]
    for i, id_ in enumerate(decs):
        links = [f'"implements:{ints[i % n_int]}"']
        sup = f'supersedes = ["{decs[i - 1]}"]\n' if i % 10 == 9 else ""
        put(root, "decisions", id_, f"Decision {i}: {text(i, 8)}",
            f'links = [{", ".join(links)}]\n{sup}paths = ["src/m{i % 40}.rs"]\n',
            f"{text(i, 120)}.\n\nWhy: {text(i + 2, 30)}.\n\nNot chosen: {text(i + 3, 30)}.")
    for i in range(n_asm):
        put(root, "assumptions", rid("asm", 9000 + i), f"Assumption {i}",
            f'paths = ["src/m{i}.rs"]\nconfidence = 0.8\nleash = 50\n', f"{text(i, 40)}.\n\nAssumed: yes")
    for i in range(n_les):
        put(root, "lessons", rid("les", 9500 + i), f"Lesson {i}: {text(i, 6)}",
            'paths = ["src"]\n', f"{text(i, 60)}.\n\nDo instead: {text(i + 4, 30)}.")
    return decs[n_dec // 2]


def run(cmd, cwd, env):
    """Wall and CPU (user + system) milliseconds of one run; CPU is None without `resource`."""
    before = resource.getrusage(resource.RUSAGE_CHILDREN) if resource else None
    t = time.perf_counter()
    out = subprocess.run([exe, *cmd], cwd=cwd, env=env, check=True, stdout=subprocess.PIPE).stdout
    wall = (time.perf_counter() - t) * 1000
    cpu = None
    if resource:
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
        cpu = (after.ru_utime - before.ru_utime + after.ru_stime - before.ru_stime) * 1000
    return wall, cpu, out


with tempfile.TemporaryDirectory() as d:
    os.mkdir(os.path.join(d, ".git"))
    env = {"PATH": os.path.dirname(exe), "HOME": d, **PROFILE}
    subprocess.run([exe, "init", "--host", "claude,codex"], cwd=d, env=env, check=True, stdout=subprocess.DEVNULL)
    times = []
    for cmd in (["status", "--json"], ["--version"]):
        for _ in range(RUNS):
            times.append((run(cmd, d, env)[0], cmd[0]))
status = sorted(t for t, c in times if c == "status")
med, p95 = statistics.median(status), status[max(int(len(status) * 0.95) - 1, 0)]
print(f"ktb status: median {med:.2f} ms, p95 {p95:.2f} ms (budget {BUDGET_MS} ms)")

# A git repo with RECORDS records, committed and synced with embeddings off.
if resource is None:
    print(f"{RECORDS} records: skipped (no resource module on this platform)")
else:
    with tempfile.TemporaryDirectory(prefix="ktesio-cold-") as d:
        big, home = os.path.join(d, "repo"), os.path.join(d, "home")
        os.makedirs(os.path.join(big, "src"))
        os.mkdir(home)
        env = {"PATH": os.environ.get("PATH", ""), "HOME": home, "KTESIO_NO_UPDATE_CHECK": "1",
               "KTESIO_APPS_DIR": home, "GIT_CONFIG_GLOBAL": os.devnull,
               "GIT_AUTHOR_NAME": "b", "GIT_AUTHOR_EMAIL": "b@example.com",
               "GIT_COMMITTER_NAME": "b", "GIT_COMMITTER_EMAIL": "b@example.com", **PROFILE}
        git = lambda *a: subprocess.run(["git", *a], cwd=big, env=env, check=True, stdout=subprocess.DEVNULL)
        git("init", "-q")
        run(["init", "--host", "claude"], big, env)
        with open(os.path.join(big, "ktesio.toml"), "a", encoding="utf-8") as f:
            f.write('\n[index]\nmodel = "off"\n')
        for i in range(40):
            with open(os.path.join(big, "src", f"m{i}.rs"), "w", encoding="utf-8") as f:
                f.write(f"pub fn f{i}() -> u32 {{ {i} }}\n")
        target = write_records(big)
        git("add", "-A")
        git("commit", "-qm", "records")
        run(["sync", "--json"], big, env)
        cpu = {}
        for name, cmd in (("status", ["status", "--json"]), ("recall <id>", ["recall", target, "--json"])):
            runs = [run(cmd, big, env) for _ in range(RUNS)]
            if cmd[0] == "recall" and target.encode() not in runs[0][2]:
                sys.exit(f"recall {target} did not return it")
            cpu[name] = statistics.median(c for _, c, _ in runs)
    print(f"{RECORDS} records: status median {cpu['status']:.1f} ms CPU, "
          f"recall <id> median {cpu['recall <id>']:.1f} ms CPU (measured only, no limit yet)")
size = os.path.getsize(exe)
print(f"binary: {size / 1e6:.2f} MB")
sys.exit(0 if med < BUDGET_MS else 1)
