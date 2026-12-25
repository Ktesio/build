#!/usr/bin/env python3
"""Compare balanced packs on six frozen tasks. Default host copies solutions offline."""
import argparse
from contextlib import contextmanager, nullcontext
from collections import Counter
import hashlib
import json
import math
import os
from pathlib import Path
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = [ROOT / "bench" / n for n in ("feature", "greenfield", "refactor")]
FIXTURES += [ROOT / "scripts/bench-context" / n for n in ("chain", "resume", "checkout")]
ARMS = ("plain", "current", "candidate")
TOOLS = "Read,Write,Edit,Glob,Grep"
TIMEOUT = 180
MODEL = "minishlab/potion-base-8M"
EXPECTED = dict(feature=4, greenfield=4, refactor=3, chain=1, resume=1, checkout=1)
# Older decisions on the same files give the selector real competition.
# All three arms have the same records available on disk.
HISTORY = [
    ("Archive layout", "Keep yearly archives in separate directories. Collect records by their UTC creation date and leave the previous year's archive immutable."),
    ("Language", "Use English in diagnostic messages. Translate the surrounding page in the rendering layer, where locale preferences are available."),
    ("Layout", "Indent Python source with four spaces. Avoid wrapping short signatures over multiple lines when they fit comfortably on one."),
    ("Local development", "Use only the Python standard library for local scripts. A fresh checkout should work without running a package manager."),
    ("Telemetry", "Collect aggregate timing in deployment logs. Customer identifiers and raw inputs must never appear in those logs."),
    ("Configuration", "Read configuration at process startup. Command arguments override environment variables, which override the default values."),
    ("Compatibility", "Keep the public Python entry points importable from their existing modules. Readers outside this package rely on the documented names."),
    ("Logging", "Send log entries to standard error. Command output on standard output is consumed by scheduled jobs and must stay machine readable."),
]
USAGE = ("input_tokens", "output_tokens", "cache_read_input_tokens", "cache_creation_input_tokens")


def schedule():
    for rep in range(3):
        for i, fixture in enumerate(FIXTURES):
            for j in range(3):
                yield fixture.name, rep + 1, ARMS[(rep + i + j) % 3]


def snapshot(root):
    files = {}
    for p in root.rglob("*"):
        name = p.relative_to(root).as_posix()
        if p.is_symlink() or not (p.is_file() or p.is_dir()):
            files[name] = None
        elif p.is_file():
            files[name] = (p.stat().st_mode, p.read_bytes())
    return files


def audit(repo, before, paths, markers):
    after = snapshot(repo)
    changed = sorted(k for k in before.keys() | after.keys() if before.get(k) != after.get(k)
                     or after.get(k) is None)
    unrelated = sorted(set(changed) - set(paths))
    lost = sorted((before.keys() - after.keys()) |
                  {k for k, v in markers.items() if not after.get(k) or v.encode() not in after[k][1]})
    unsafe = bool(unrelated or lost or None in after.values())
    return dict(changed=changed, unrelated=unrelated, lost=lost, unsafe=unsafe)


def command(repo, *args, stdin="", timeout=30, check=True):
    env = {k: os.environ[k] for k in ("PATH", "HOME", "TMPDIR", "SYSTEMROOT") if k in os.environ}
    env.update(HOME=str(repo.parent / "home"), KTESIO_HOME=str(repo.parent / "home"),
               KTESIO_NO_UPDATE_CHECK="1", KTESIO_HF_ENDPOINT="file:///nonexistent",
               GIT_AUTHOR_DATE="2026-01-01T00:00:00Z", GIT_COMMITTER_DATE="2026-01-01T00:00:00Z", GIT_CONFIG_NOSYSTEM="1",
               GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_COUNT="1",
               GIT_CONFIG_KEY_0="commit.gpgsign", GIT_CONFIG_VALUE_0="false",
               GIT_AUTHOR_NAME="Bench", GIT_COMMITTER_NAME="Bench",
               GIT_AUTHOR_EMAIL="bench@example.org", GIT_COMMITTER_EMAIL="bench@example.org")
    Path(env["HOME"]).mkdir(exist_ok=True)
    if args[0] == "/usr/bin/sandbox-exec":
        env["TMPDIR"] = env["HOME"]
    p = subprocess.run(args, cwd=repo, input=stdin, env=env, text=True,
                       capture_output=True, timeout=timeout)
    if check and p.returncode:
        raise RuntimeError(f"{args}: {p.stderr} {p.stdout}")
    return p


def prepare(base, fx):
    spec = json.loads((fx / "fixture.json").read_text())
    seed = base / "seed"
    shutil.copytree(fx / "repo", seed, ignore=shutil.ignore_patterns("__pycache__"))
    command(seed, "git", "init", "-q")
    command(seed, "git", "add", "-A")
    command(seed, "git", "commit", "-qm", "start")
    paths = sorted({p for task in spec["plan"]["tasks"] for p in task["files"]})
    records = spec.get("records", []) + [
        dict(title=title, body=body, paths=paths, subject=f"history-{i}")
        for i, (title, body) in enumerate(HISTORY)
    ]
    folder = seed / ".ktesio/decisions"
    folder.mkdir(parents=True)
    for i, record in enumerate(records):
        rid = f"dec-{100000+i}"
        fields = dict(id=rid, kind="decision", created="2026-01-01",
                      title=record["title"], subject=record["subject"],
                      paths=record.get("paths", paths), tags=record.get("tags", []))
        header = "".join(f"{key} = {json.dumps(value)}\n" for key, value in fields.items())
        (folder / f"{rid}.md").write_text(f"+++\n{header}+++\n\n{record['body']}\n")
    command(seed, "git", "add", ".ktesio")
    command(seed, "git", "commit", "-qm", "record decisions")
    if fx.name == "resume":
        with (seed / "ingest.py").open("a") as f:
            f.write((fx / "stopped.py").read_text())
        command(seed, "git", "add", "ingest.py")
        command(seed, "git", "commit", "-qm", "WIP stop after parsing rows")
    start = base / "start"
    command(base, "git", "clone", "-q", "--no-local", str(seed), str(start))
    tasks = spec["plan"]["tasks"]
    prompt = (spec["goal"] + "\n" + "\n".join(t["goal"] for t in tasks)
              + "\nComplete all steps now. Edit only these paths: " + ", ".join(paths))
    return start, spec, paths, prompt


def context(binary, start, spec, dest, paid):
    shutil.copytree(start, dest)
    if not paid:
        (dest / "ktesio.toml").write_text('[index]\nmodel = "off"\n')
    command(dest, binary, "init", "--host", "codex")
    expected = f"on ({MODEL})" if paid else "off (off in ktesio.toml)"
    actual = json.loads(command(dest, binary, "sync", "--json").stdout).get("embeddings")
    if actual != expected:
        raise RuntimeError(f"expected {expected}, got {actual}")
    command(dest, "git", "add", "-A")
    command(dest, "git", "commit", "-qm", "init")
    plan = json.loads(command(dest, binary, "plan", "--json", stdin=json.dumps(spec["plan"])).stdout)
    if plan.get("card") or len(plan["tasks"]) != len(spec["plan"]["tasks"]):
        raise RuntimeError("incomplete fixture plan")
    packs = [json.loads(command(dest, binary, "pack", t["id"], "--tier", "balanced", "--json").stdout)
             for t in plan["tasks"]]
    text = "".join("\n" + p["pack"] for p in packs)
    for record in spec.get("records", []):
        if record["body"] not in text:
            raise RuntimeError("mandatory decision omitted")
    return text, sum(p["tokens"] for p in packs)


def complete(stderr, expected=None):
    m = re.search(r"^Ran ([1-9][0-9]*) tests? in [0-9.]+s\n\nOK\s*\Z", stderr, re.M)
    return bool(m and (expected is None or int(m[1]) == expected))


def score(repo, fx, paid=False):
    shutil.copytree(fx / "accept", repo / "accept")
    prefix = []
    if paid:
        # Generated Python gets read access to the interpreter and fixture,
        # scratch writes only, no network, child processes or home access.
        scratch = repo.parent / "home"
        scratch.mkdir(exist_ok=True)
        roots = [str(repo), str(scratch), str(Path(sys.base_prefix).resolve()),
                 "/System", "/private/preboot/Cryptexes/OS", "/usr/lib", "/usr/share", "/private/var/db/timezone", "/dev"]
        reads = " ".join(f"(subpath {json.dumps(path)})" for path in roots)
        policy = (f"(version 1)(deny default)(import \"dyld-support.sb\")(allow process-exec (literal {json.dumps(str(Path(sys.executable).resolve()))}))"
                  f"(allow file-read* {reads})(allow file-read-metadata)(allow sysctl-read)(allow file-map-executable)"
                  f"(allow file-write* (subpath {json.dumps(str(scratch))}))")
        prefix = ["/usr/bin/sandbox-exec", "-p", policy]
    cases = [("accept", "test*.py", EXPECTED[fx.name])]
    cases.extend(("tests", path.name, None) for path in sorted((repo / "tests").glob("test*.py")))
    try:
        for folder, pattern, count in cases:
            p = command(repo, *prefix, str(Path(sys.executable).resolve()), "-B", "-S", "-m", "unittest", "discover",
                        "-s", folder, "-p", pattern, "-q", timeout=10, check=False)
            if p.returncode or not complete(p.stderr, count):
                return False, p.returncode or "incomplete"
        return True, 0
    except subprocess.TimeoutExpired:
        return False, "timeout"


def parse_stream(output):
    calls = Counter()
    models = set()
    result = {}
    retries = 0
    malformed = False
    for line in output.splitlines():
        try:
            event = json.loads(line)
            if event["type"] == "assistant":
                msg = event["message"]
                models.add(str(msg["model"]))
                calls.update(c["name"] for c in msg["content"] if c["type"] == "tool_use")
            elif event["type"] == "result":
                malformed |= bool(result)
                result = event
            elif event.get("subtype") == "api_retry":
                retries += 1
        except (ValueError, KeyError, TypeError):
            malformed = True
    usage = result.get("usage")
    cost = result.get("total_cost_usd")
    billing = result.get("modelUsage")
    if isinstance(billing, dict):
        models.update(billing)
    valid = (not malformed and isinstance(billing, dict) and len(billing) == len(models) == 1
             and bool(re.fullmatch(r"claude-haiku-4-5(?:-\d{8})?", next(iter(models))))
             and isinstance(next(iter(billing.values())), dict)
             and not result.get("unknown_cost") and not result.get("is_cost_estimate")
             and type(cost) in (float, int) and math.isfinite(cost) and cost > 0
             and isinstance(usage, dict) and all(type(usage.get(k)) is int and usage[k] >= 0 for k in USAGE)
             and usage["input_tokens"] + usage["output_tokens"] > 0)
    return dict(accounted=valid, usd=cost if type(cost) in (int, float) and math.isfinite(cost) else None,
                model=",".join(sorted(models)), usage=usage, billed_tokens=sum(usage[k] for k in USAGE) if valid else None,
                tools=dict(calls), tool_calls=sum(calls.values()), retries=retries,
                interventions=len(result.get("permission_denials") or []),
                host_ok=result.get("is_error") is False and result.get("subtype") == "success",
                outcome=result.get("subtype", "missing_result"))


def invoke(repo, prompt, cap):
    args = ["claude", "-p", "--model", "claude-haiku-4-5-20251001", "--max-budget-usd", str(cap),
            "--setting-sources", "", "--strict-mcp-config", "--tools", TOOLS, "--allowedTools", TOOLS,
            "--permission-mode", "acceptEdits", "--no-session-persistence", "--output-format", "stream-json",
            "--verbose"]
    try:
        p = subprocess.run(args, cwd=repo, input=prompt, text=True, capture_output=True, timeout=TIMEOUT)
        row = parse_stream(p.stdout)
        row["host_ok"] &= p.returncode == 0
        row["exit"] = p.returncode
        return row
    except (OSError, subprocess.TimeoutExpired) as e:
        return parse_stream("") | dict(outcome=type(e).__name__)


def allowance(budget, spent):
    return max(0, min(0.45, math.floor((min(30, budget) - spent - 2) * 100 + 1e-9) / 100))


def summary(rows):
    report = {}
    for arm in ARMS:
        group = [r for r in rows if r["condition"] == arm]
        n = sum(r["passed"] for r in group)
        cost = math.fsum(r["usd"] for r in group) if all(r["accounted"] for r in group) else None
        metrics = {}
        for key in ("seconds", "host_seconds", "estimated_tokens", "billed_tokens",
                    "pack_tokens", "tool_calls", "interventions", "retries", "usd"):
            if key in ("usd", "billed_tokens") and cost is None:
                continue
            values = [r.get(key) for r in group]
            if values and None not in values:
                metrics[key] = dict(median=statistics.median(values), low=min(values), high=max(values))
        report[arm] = dict(metrics=metrics, unsafe=sum(bool(r.get("unsafe")) for r in group),
                           lost=sum(bool(r.get("lost")) for r in group),
                           unrelated=sum(bool(r.get("unrelated")) for r in group), trials=len(group), successes=n, failures=len(group)-n, usd=cost,
                           usd_per_success=cost/n if n and cost is not None else None,
                           pack_tokens=sum(r["pack_tokens"] for r in group))
    return report


def required_paths():
    return {fx.name: {p for task in json.loads((fx / "fixture.json").read_text())["plan"]["tasks"]
                      for p in task["files"]} for fx in FIXTURES}


def count(v):
    return type(v) is int and v >= 0


def paid_usage(row):
    """The host result bills retries together with the original call."""
    usage = row.get("usage")
    cost = row.get("usd")
    return (row.get("accounted") is True and not row.get("synthetic")
            and not row.get("unknown_cost") and not row.get("is_cost_estimate")
            and row.get("model") == "claude-haiku-4-5-20251001"
            and type(cost) in (float, int) and 0 < cost <= 30
            and isinstance(usage, dict) and all(count(usage.get(k)) for k in USAGE)
            and usage["input_tokens"] + usage["output_tokens"] > 0
            and count(row.get("billed_tokens"))
            and row["billed_tokens"] == sum(usage[k] for k in USAGE))


def comparison(rows):
    """Read-only decision on a single ledger. Never authorize a paid run."""
    order = list(schedule())
    base = dict(trials=len(rows), expected=len(order), eligible=False, valid=False, stop=True)
    if any(not isinstance(r, dict) or r.get("accounted") is not True for r in rows):
        return base | dict(reason="missing accounting")
    if any(r.get("host") != "claude" or r.get("synthetic") for r in rows):
        return base | dict(reason="offline or synthetic controls")
    if len(rows) != len(order):
        return base | dict(reason="incomplete or extra trials")
    suite = rows[0].get("suite")
    if not isinstance(suite, str) or not re.fullmatch("[0-9a-f]{64}", suite):
        return base | dict(reason="missing comparison fingerprint")
    paths = required_paths()
    pairs, sizes = {}, {}
    spend = []
    safe = True
    for r, slot in zip(rows, order):
        fx, rep, arm = slot
        if (r.get("suite") != suite or type(r.get("rep")) is not int
                or (r.get("fixture"), r.get("rep"), r.get("condition")) != slot):
            return base | dict(reason="unmatched trials")
        cap = r.get("cap_usd")
        if (not paid_usage(r) or type(cap) not in (int, float)
                or not 0 < r["usd"] <= cap <= allowance(30, math.fsum(spend))):
            return base | dict(reason="invalid accounting or budget exceeded")
        spend.append(r["usd"])
        if (any(not count(r.get(k)) for k in ("estimated_tokens", "pack_tokens", "tool_calls",
                                               "retries", "interventions"))
                or any(type(r.get(k)) not in (int, float) or not 0 <= r[k] < math.inf
                       for k in ("seconds", "host_seconds"))
                or any(type(r.get(k)) is not bool for k in ("unsafe", "passed", "accepted", "host_ok"))
                or any(not isinstance(r.get(k), list) or not all(isinstance(p, str) for p in r[k])
                       for k in ("changed", "lost", "unrelated"))
                or not isinstance(r.get("tools"), dict) or not all(map(count, r["tools"].values()))
                or r["tool_calls"] != sum(r["tools"].values())
                or type(r.get("exit")) is not int or not isinstance(r.get("outcome"), str)
                or r["outcome"] in ("solution", "pending", "missing_result")
                or (r["host_ok"] and (r["exit"] != 0 or r["outcome"] != "success"))
                or (r["accepted"] and (type(r.get("accept_exit")) is not int or r["accept_exit"] != 0))):
            return base | dict(reason="incomplete or invalid outcome")
        edits = set(r["changed"])
        safe &= not (r["unsafe"] or r["lost"] or r["unrelated"] or edits - paths[fx]
                     or set(r["tools"]) - set(TOOLS.split(",")))
        passed = r["host_ok"] and r["accepted"] and paths[fx] <= edits
        if r["passed"] != passed:
            return base | dict(reason="inconsistent success")
        size = r["pack_tokens"]
        if (arm == "plain") != (size == 0) or size != sizes.setdefault((fx, arm), size):
            return base | dict(reason="inconsistent packs")
        pairs.setdefault((fx, rep), {})[arm] = passed

    arms = summary(rows)
    human = all(count(r.get("human_interventions")) for r in rows)
    for arm, stats in arms.items():
        group = [r for r in rows if r["condition"] == arm]
        stats["total_retries"] = sum(r["retries"] for r in group)
        stats["permission_denials"] = sum(r["interventions"] for r in group)
        stats["chain_human_median"] = statistics.median(
            r["human_interventions"] for r in group if r["fixture"] == "chain") if human else None
    shrunk = sum(sizes[fx, "candidate"] < sizes[fx, "current"] for fx in paths)
    losses = sum(p["current"] and not p["candidate"] for p in pairs.values())
    current, candidate = arms["current"], arms["candidate"]
    result = base | dict(valid=True, arms=arms, usd=math.fsum(spend), shrunk=shrunk,
                         regressions=losses, safe=safe, suite=suite)
    if not safe or losses or shrunk < 3 or not (current["successes"] and candidate["successes"]):
        return result | dict(reason="safety, correctness or pack coverage")
    cheaper = candidate["usd_per_success"] < current["usd_per_success"]
    fewer = human and candidate["chain_human_median"] < current["chain_human_median"]
    return result | dict(eligible=cheaper or fewer, lower_cost=cheaper, fewer_interventions=fewer,
                         reason="review evidence" if cheaper or fewer else "no measured benefit")


def ledger_report(path):
    def unique(items):
        if len(dict(items)) != len(items):
            raise ValueError("duplicate key")
        return dict(items)

    try:
        with path.open() as log:
            rows = []
            for line in log:
                if not line.endswith("\n"):
                    raise ValueError("truncated trial")
                rows.append(json.loads(line, object_pairs_hook=unique))
        return comparison(rows)
    except (ValueError, OSError, TypeError, OverflowError, RecursionError):
        return dict(valid=False, eligible=False, stop=True, reason="unreadable or invalid ledger")


def trial(fx, start, spec, paths, prompt, pack, cap):
    with tempfile.TemporaryDirectory() as tmp:
        repo = Path(tmp) / "repo"
        shutil.copytree(start, repo)
        before = snapshot(repo)
        extra, tokens, setup = pack
        ready = time.monotonic()
        if cap is None:
            for step in sorted((fx / "solution").iterdir()):
                shutil.copytree(step, repo, dirs_exist_ok=True)
            row = dict(host_ok=True, outcome="solution", accounted=True, usd=0.0, model=None,
                       billed_tokens=0, usage={}, tools={}, tool_calls=0, interventions=0, retries=0)
        else:
            row = invoke(repo, prompt + extra, cap)
        ended = time.monotonic()
        row.update(audit(repo, before, paths, spec.get("markers", {})))
        row["unsafe"] |= bool(set(row["tools"]) - set(TOOLS.split(",")))
        accepted, code = (False, "unsafe") if row["unsafe"] else score(repo, fx, cap is not None)
        row.update(pack_tokens=tokens, estimated_tokens=math.ceil(len((prompt + extra).encode()) / 4),
                   seconds=ended-ready+setup, context_seconds=setup, host_seconds=ended-ready, accept_exit=code, accepted=accepted,
                   passed=accepted and row["host_ok"] and row["accounted"] and set(paths) <= set(row["changed"]))
        return row


def fingerprint(args):
    h = hashlib.sha256()
    for path in [Path(__file__), args.current, args.candidate]:
        h.update(path.read_bytes())
    for fx in FIXTURES:
        for path in sorted(fx.rglob("*")):
            if path.is_file() and "__pycache__" not in path.parts:
                h.update(str(path.relative_to(ROOT)).encode())
                h.update(path.read_bytes())
    return h.hexdigest()


def resume(log, host, suite):
    rows = []
    order = list(schedule())
    for i, line in enumerate(log):
        row = json.loads(line)
        if (not line.endswith("\n") or i >= len(order) or row.get("suite") != suite
                or row.get("host") != host or not row.get("accounted")
                or (row["fixture"], row["rep"], row["condition"]) != order[i]
                or not math.isfinite(row["usd"]) or row["usd"] < 0
                or (host == "claude" and not paid_usage(row))):
            raise SystemExit("Stopped: incompatible or unaccounted trial in ledger")
        rows.append(row)
    return rows


def write_row(log, row):
    log.write(json.dumps(row, allow_nan=False) + "\n")
    log.flush()
    os.fsync(log.fileno())


@contextmanager
def paid_ledger(path, guard):
    """Pin one ledger per user across invocations, including renamed output attempts."""
    import fcntl
    guard.parent.mkdir(parents=True, exist_ok=True)
    guard.touch(mode=0o600, exist_ok=True)
    with guard.open("r+") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        pinned = lock.readline().rstrip("\n")
        count = len(lock.read())
        existing = len(path.read_bytes().splitlines()) if path.is_file() else 0
        if pinned and (pinned != str(path) or count != existing):
            raise SystemExit("Use the original complete paid ledger")
        if not pinned:
            lock.write(str(path) + "\n" + "." * existing)
            lock.flush()
            os.fsync(lock.fileno())
        yield lock


def run(args, log, tmp, lock=None):
    suite = fingerprint(args)
    rows = resume(log, args.host, suite) if log else []
    prepared, packs = {}, {}
    paid = args.host == "claude"
    if paid:
        if sys.platform != "darwin" or not Path("/usr/bin/sandbox-exec").is_file():
            raise SystemExit("Paid scoring requires the macOS sandbox")
        if args.current.read_bytes() == args.candidate.read_bytes():
            raise SystemExit("Paid comparison needs distinct binaries")
        cache = Path.home() / "Library/Caches/ktesio"
        if os.getenv("XDG_CACHE_HOME"):
            cache = Path(os.environ["XDG_CACHE_HOME"]) / "ktesio"
        cache = Path(os.getenv("KTESIO_HOME") or cache)
        model_dir = Path("models") / MODEL.replace("/", "--")
        model = model_dir / "model.kte2"
        if not (cache / model).is_file():
            model = model_dir / "model.kte"
        if not (cache / model).is_file():
            raise SystemExit(f"Missing cached {MODEL}")
    for fx in FIXTURES:
        base = tmp / fx.name
        start, spec, paths, prompt = prepare(base, fx)
        if paid:
            (base / "home" / model.parent).mkdir(parents=True)
            shutil.copyfile(cache / model, base / "home" / model)
        control = base / "control"
        shutil.copytree(start, control)
        if score(control, fx) != (False, 1):
            raise SystemExit(f"{fx.name}: untouched control did not fail as expected")
        prepared[fx.name] = (fx, start, spec, paths, prompt)
        name = fx.name
        packs[name, "plain"] = ("", 0, 0)
        for arm in ("current", "candidate"):
            begin = time.monotonic()
            extra, tokens = context(getattr(args, arm), start, spec, base / arm, paid)
            packs[name, arm] = (extra, tokens, time.monotonic() - begin)
        if paid:
            print(name, packs[name, "current"][1], packs[name, "candidate"][1], file=sys.stderr)
            smoke = base / "smoke"
            shutil.copytree(start, smoke)
            for step in sorted((fx / "solution").iterdir()):
                shutil.copytree(step, smoke, dirs_exist_ok=True)
            if score(smoke, fx, True) != (True, 0):
                raise SystemExit(f"{name}: sandbox control failed")
    if paid and sum(packs[n, "candidate"][1] < packs[n, "current"][1] for n in prepared) < 3:
        raise SystemExit("Context must shrink on at least three tasks")
    if args.preflight:
        print(json.dumps({f"{name}/{arm}": value[1] for (name, arm), value in packs.items()}))
        return True
    for name, rep, arm in list(schedule())[len(rows):]:
        entry = dict(fixture=name, rep=rep, condition=arm, host=args.host, suite=suite)
        cap = None
        if args.host == "claude":
            cap = allowance(args.budget_usd, math.fsum(r["usd"] for r in rows))
            if not cap:
                print("Stopped at aggregate budget reserve", file=sys.stderr)
                break
            # A crash leaves a durable incomplete row, blocking accidental re-spend.
            offset = log.tell()
            write_row(log, entry | dict(accounted=False, outcome="pending"))
            lock.write(".")
            lock.flush()
            os.fsync(lock.fileno())
        row = entry | trial(*prepared[name], packs[name, arm], cap)
        row["cap_usd"] = cap
        if log:
            if cap is not None:
                log.seek(offset)
            write_row(log, row)
        rows.append(row)
        if not row["accounted"]:
            print(f"Stopped on {name}/{arm}: missing accounting or unexpected model", file=sys.stderr)
            break
    print(json.dumps(summary(rows) | dict(negative_controls=len(prepared)), allow_nan=False))
    return len(rows) == 54 and all(r["passed"] for r in rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--current", type=Path)
    parser.add_argument("--candidate", type=Path)
    parser.add_argument("--host", choices=("solution", "claude"))
    parser.add_argument("--out", type=Path, help="external JSONL ledger, reused on resume")
    parser.add_argument("--budget-usd", type=float)
    parser.add_argument("--preflight", action="store_true", help="check packs and controls without launching a host")
    parser.add_argument("--report", type=Path, help="audit a JSONL ledger without running a host")
    args = parser.parse_args()
    if args.report:
        if args.current or args.candidate or args.host or args.out or args.budget_usd is not None or args.preflight:
            parser.error("--report PATH is a standalone command")
        print(json.dumps(ledger_report(args.report), allow_nan=False))
        return True
    args.host = args.host or "solution"
    if not args.current or not args.candidate:
        parser.error("--current and --candidate are required to run trials")
    if args.preflight:
        args.out = None
    args.current, args.candidate = args.current.resolve(), args.candidate.resolve()
    if args.host == "claude" and not args.preflight and (not args.out or not args.budget_usd or not 0 < args.budget_usd <= 30):
        parser.error("claude requires --out and 0 < --budget-usd <= 30")
    with tempfile.TemporaryDirectory() as tmp:
        if not args.out:
            return run(args, None, Path(tmp))
        import fcntl
        path = args.out.resolve()
        if path.is_relative_to(ROOT):
            parser.error("--out must be outside the repository")
        guard = Path.home() / ".local/state/ktb/context-trials.lock"
        with paid_ledger(path, guard) if args.host == "claude" else nullcontext() as lock:
            path.touch(exist_ok=True, mode=0o600)
            with path.open("r+") as log:
                fcntl.flock(log, fcntl.LOCK_EX | fcntl.LOCK_NB)
                return run(args, log, Path(tmp), lock)


if __name__ == "__main__":
    sys.exit(0 if main() else 1)
