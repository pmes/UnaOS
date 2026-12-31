"""OUTSIDE pins (SR10820): the outside things the tree pins that are not crates. See outside.toml's head."""
from __future__ import annotations

import concurrent.futures as cf
import hashlib
import json
import re
import subprocess
import time
import tomllib
import urllib.error
import urllib.request
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
TABLE = HERE / "outside.toml"
ANSWERS = HERE / "outside.json"   # what the refresh wrote; no hand writes there
MD = Path("docs/dev/evidence/deps/PINS.md")


def key(v: str) -> tuple:
    """every number in the version, in order; a pre-release word after them sorts below the release"""
    if re.fullmatch(r"20\d\d[a-z]", v):   # the time zone database: 2026f
        v = f"{v[:4]}.{ord(v[4]) - 96}"
    m = re.search(r"\d+(?:[._-]\d+)*", v)
    if not m:
        return ()
    pre = re.match(r"-?(alpha|beta|rc|dev|init)", v[m.end():])
    nums = tuple(int(n) for n in re.split(r"[._-]", m.group(0)))
    return nums + (0,) * (6 - len(nums)) + ((-1,) if pre else (0,))


def newer(a: str, b: str) -> bool:
    return key(a) > key(b)


def seal(rows: dict) -> str:
    return hashlib.sha256(json.dumps(rows, sort_keys=True).encode()).hexdigest()


def read_answers(p: Path) -> tuple[dict, str | None]:
    """({name: {latest, asked, failed, ..}}, a fault): the refresh seals its answers, and no others are believed"""
    if not p.exists():
        return {}, f"{p.name} is not there; {REFRESH}"
    try:
        t = json.loads(p.read_text())
        rows = t["rows"]
    except (ValueError, KeyError):
        t = rows = {}
    return rows, None if rows and t.get("sum") == seal(rows) else f"{p.name} was not written by the refresh (its sum does not fit); {REFRESH}"


def write_answers(p: Path, rows: dict) -> None:
    body = ",\n".join(f"  {json.dumps(k)}: {json.dumps(v)}" for k, v in rows.items())
    p.write_text(f'{{"sum": "{seal(rows)}",\n "rows": {{\n{body}\n}}}}\n')


def answer(old: dict | None, latest: str | None, **more) -> dict:
    """the row a refresh writes; with no answer the old one stays with its own date, and `failed` says when"""
    today = date.today().isoformat()
    if latest is None:
        return {"latest": "", "asked": "", **(old or {}), "failed": today}
    return {"latest": latest, "asked": today, "failed": "", **more}


def question(r: dict) -> str:
    """an answer belongs to the question it was asked with, and to the pin it was asked about: whoever moves `pinned` or
    `at` asks again, and the refresh compares the two"""
    return hashlib.sha256("\n".join(str(r.get(k, "")) for k in ("read", "probe", "match", "path", "only", "pinned", "at")).encode()).hexdigest()[:12]


def load(table: Path = TABLE, answers: Path = ANSWERS) -> tuple[list[dict], str | None]:
    """the rows, each with its saved answer"""
    saved, why = read_answers(answers)
    rows = tomllib.loads(table.read_text()).get("outside", [])
    for r in rows:
        a = saved.get(r["name"], {})
        r["latest"] = ""      # one typed into the table is not read
        r["asked"] = r["failed"] = ""
        if a.get("of") == question(r):
            r.update(a)
    return rows, why


MAX_AGE = 30          # days a refresh stays good; after that the gate is red until the next one
AHEAD = "a stable release"   # held because the tree is past the newest stable release: a downgrade is never made
SCHEDULE = "nightly"  # a nightly is not a release: its age is a schedule (the coordinating seat, 2026-12-30), counted from the pin's own date
WARN_DAYS, RED_DAYS = 28, 42   # 42 days: one release cycle of Rust
HOLD_DAYS = 90        # the farthest day a hold may end
NEEDS = ("a real machine", "the owner's files", "a missing SDK", AHEAD)   # the only reasons a pin may be held
REFRESH = "run tools/deps-audit/run.py --refresh"


def day(text) -> date | None:
    """`2026-12-30`, or None for what is not a day (2026-13-45)"""
    try:
        return date.fromisoformat(text) if re.fullmatch(r"\d{4}-\d\d-\d\d", text) else None
    except ValueError:
        return None


def hold_fault(r: dict, latest: str) -> str | None:
    """a held row must say why, what it needs, who releases it, since when, and until which day (and version)"""
    if "schedule" in r:
        return "held, and it has a `schedule`: a nightly is moved, not held"
    if r.get("needs") not in NEEDS:
        return f"held, and `needs` is not one of {', '.join(NEEDS)}"
    for k, what in (("held", "reason"), ("releases", "name of who releases it")):
        if not str(r.get(k) or "").strip():
            return f"held without a {what}"
    since, today = day(str(r.get("since", ""))), date.today()
    if not since or since > today:
        return f"held without a day it began (`since` = {r.get('since', 'nothing')})"
    version, _, end = str(r.get("until", "")).rpartition(" ")
    if not day(end):
        return "held without an end: `until` is a day, or a version and a day"
    if day(end) < today:
        return f"its hold ended on {end}: judge it again"
    if (day(end) - today).days > HOLD_DAYS:
        return f"held until {end}, more than {HOLD_DAYS} days ahead"
    if version and latest and version != latest:   # `latest` is the newest there is, so any other is past or not there
        return (f"its hold ended at {version}: {latest} is out" if newer(latest, version)
                else f"held until {version}, which its upstream does not list (its newest is {latest})")
    return None


def nightly(r: dict) -> tuple[str, str]:
    """a pin that is a day: too old is counted in days, and the newest nightly does not matter"""
    pin = day(r["pinned"].removeprefix("nightly-"))
    if r["schedule"] != SCHEDULE or "nightly" not in r.get("read", "") or not pin:
        return "fault", f"`schedule` is only for a dated Rust nightly, and the pin is {r['pinned']}"
    days = (date.today() - pin).days
    if days < 0:
        return "fault", f"pinned {r['pinned']}, a day that has not come"
    words = f"pinned {r['pinned']}, {days} days old; move it in a commit of its own, with the self-build rungs run again"
    if days >= RED_DAYS:
        return "behind", f"{words} (red from {RED_DAYS} days)"
    return ("late", f"{words} (red from {RED_DAYS} days)") if days >= WARN_DAYS else ("current", "")


def hold_line(name: str, pinned: str, latest: str, r: dict) -> str:
    return f"HELD {name}: pinned {pinned}, latest {latest or 'not asked'}; since {r['since']}, until {r['until']}: {r['held']} ({r['releases']})"


def age_fault(a: dict) -> str | None:
    """an answer is good only while it is recent"""
    if a.get("failed"):
        return f"its upstream did not answer the refresh of {a['failed']}"
    try:
        days = (date.today() - date.fromisoformat(a.get("asked", ""))).days
    except ValueError:
        return "no answer saved"
    if days < 0:
        return f"asked {a['asked']}, a day that has not come"
    if days > MAX_AGE:
        return f"asked {a['asked']}, more than {MAX_AGE} days ago"
    return None


def stale(rows: dict) -> int:
    """prints one line for each reason with the names it is true of; returns how many names"""
    why = {}
    for name, a in rows.items():
        if f := age_fault(a):
            why.setdefault(f, []).append(name)
    for f, names in why.items():
        print(f"STALE {f}; {REFRESH}: {', '.join(names)}")
    return sum(map(len, why.values()))


def behind(r: dict) -> str | None:
    latest = r["latest"]
    if not latest:
        return None      # `stale` has said it
    if r["probe"] == "bytes":
        return None if latest.startswith("same") else f"its upstream files: {latest}"
    if r["probe"] == "head":   # no releases: the newest commit, as of the last refresh
        return None if latest == r["pinned"] else f"pinned commit {r['pinned']}, newest commit {latest}"
    if newer(r["pinned"], latest):
        return f"pinned {r['pinned']} is past the newest stable release, {latest}: hold it, needs = \"{AHEAD}\""
    # `commit <id>`: a commit older than the release `latest` names
    if r["pinned"].startswith("commit ") or newer(latest, r["pinned"]):
        return f"pinned {r['pinned']}, latest stable {latest}"
    return None


def names_pin(r: dict) -> bool:
    """does the pin's own text say the version the row says? one that is a commit id is compared by the refresh"""
    v = re.search(r"\d+(?:[._-]\d+)*[a-z]?", r["pinned"])
    return (r["probe"] not in ("tags", "page") or bool(re.search(r"\b[0-9a-f]{40}\b", r["at"]))
            or bool(v) and any(x in r["at"] for x in (v[0], v[0].replace(".", "_"), v[0].replace(".", "-"))))


def judge(root: Path, r: dict) -> tuple[str, str]:
    """('current' | 'late', a warning | 'behind' | 'held' | 'fault', the words)"""
    p = root / r["file"]
    if not p.exists():
        return "fault", f"{r['file']} is gone"
    if r["at"] not in p.read_text(errors="replace"):
        return "fault", f"`{r['at']}` is not in {r['file']}: the pin moved and its row did not"
    if r.get("probe") not in ("tags", "page", "head", "bytes"):
        return "fault", "no way to ask for a newer one (`probe`)"
    if not names_pin(r):
        return "fault", f"the row says {r['pinned']}, its pin says `{r['at']}`"
    if any(k in r for k in ("held", "needs", "releases", "since", "until")):
        why = hold_fault(r, r["latest"])
        if not why and r["needs"] == AHEAD and r["latest"] and not newer(r["pinned"], r["latest"]):   # a stable release has caught up
            return "behind", f"held at {r['pinned']} until a stable release reached it: {r['latest']} has"
        return ("fault", why) if why else ("held", hold_line(r["name"], r["pinned"], r["latest"], r))
    if "schedule" in r:
        return nightly(r)
    why = behind(r)
    return ("behind", why) if why else ("current", "")


def check(root: Path, table: Path = TABLE, answers: Path = ANSWERS) -> tuple[int, int, int]:
    """offline; prints a line for each fault, late pin and held pin; returns (failing, held, warned)"""
    rows, why = load(table, answers)
    bad, held = stale({r["name"]: r for r in rows}), 0
    warned = 0
    if why:
        bad += 1
        print(f"STALE {why}")
    for r in rows:
        state, words = judge(root, r)
        if state == "held":
            held += 1
            print(words)
        elif state == "late":
            warned += 1
            print(f"WARN {r['name']}: {words}")
        elif state != "current":
            bad += 1
            print(f"OUTSIDE {r['name']}: {words}")
    if not rows:
        bad += 1
        print("OUTSIDE: the table is empty")
    print(f"deps-audit --check (outside): {len(rows)} pins, {bad} failing, {warned} warned, {held} held")
    return bad, held, warned


def get(url: str, ctx) -> bytes:
    req = urllib.request.Request(url, headers={"User-Agent": "deps-audit"})
    for again in (2, 8, 30, 0):
        try:
            with urllib.request.urlopen(req, context=ctx, timeout=120) as f:
                return f.read()
        except (ConnectionError, TimeoutError, urllib.error.URLError) as e:
            if isinstance(e, urllib.error.HTTPError) or not again:
                raise
            time.sleep(again)


def commit(repo: str, ctx, sha: str = "", path: str = "") -> str:
    """`<date> <id>` of the newest commit (under `path`), of the main branch or as seen from `sha`"""
    q = f"https://api.github.com/repos/{repo}/commits?per_page=1" + (f"&sha={sha}" if sha else "") + (f"&path={path}" if path else "")
    c = json.loads(get(q, ctx))[0]
    return f"{c['commit']['committer']['date'][:10]} {c['sha'][:12]}"


def get_or_ask(url: str, ctx) -> bytes | None:
    """the bytes; None for a file over 4 MB, which is only asked for (the test that uses it checks its digest)"""
    req = urllib.request.Request(url, method="HEAD", headers={"User-Agent": "deps-audit"})
    try:
        with urllib.request.urlopen(req, context=ctx, timeout=60) as f:
            if int(f.headers.get("Content-Length") or 0) > 4_000_000:
                return None
    except (ConnectionError, TimeoutError):
        pass
    return get(url, ctx)


def same_bytes(text: str, only: str, ctx) -> str:
    """every line with an address: do the bytes there still have the SHA-256 on that line (or on the next, `sha256 <hex>`)?"""
    lines, rows = text.splitlines(), []
    for ln, after in zip(lines, lines[1:] + [""]):
        m = re.search(r"https?://[^\s|]+", ln)
        if ln.startswith("#") or not m or not re.search(only, m.group(0)):
            continue
        h = re.search(r"\b[0-9a-f]{64}\b", ln) or re.match(r"sha256 ([0-9a-f]{64})\b", after)
        rows.append((m.group(0), h.group(h.lastindex or 0) if h else ""))
    if not rows:
        raise ValueError("no addresses in the list")

    def one(row):
        try:
            if not row[1]:
                return "nodigest"
            b = get_or_ask(row[0], ctx)
            if b is None:
                return "large"
            return "" if hashlib.sha256(b).hexdigest() == row[1] else "changed"
        except urllib.error.HTTPError as e:
            if e.code in (404, 410):
                return "gone"
            raise
    with cf.ThreadPoolExecutor(4) as ex:
        got = list(ex.map(one, sorted(set(rows))))
    n = {k: got.count(k) for k in ("changed", "gone", "nodigest")}
    if not any(n.values()):
        return "same" + (f"; {got.count('large')} of {len(got)} are over 4 MB and were only asked for" if "large" in got else "")
    return f"{n['changed']} changed, {n['gone']} gone, {n['nodigest']} without a digest, of {len(got)}"


def ask(r: dict, ctx, root: Path) -> str | None:
    """the newest version the row's upstream offers"""
    if r["probe"] == "bytes":
        return same_bytes((root / r["file"]).read_text(), r.get("only", ""), ctx)
    if r["probe"] == "head":
        repo = r["read"].removeprefix("https://github.com/")
        path = r.get("path", "")
        pin = re.search(r"[0-9a-f]{12,40}", r["at"]).group(0)
        if "only" in r:   # of a repository with many commits a day: did a file we use change since the pin?
            c = json.loads(get(f"https://api.github.com/repos/{repo}/compare/{pin}...HEAD?per_page=1", ctx))
            files = c.get("files", [])   # GitHub names 300 at most
            if c["base_commit"]["sha"].startswith(r["pinned"].split()[1]) and len(files) < 300 and not any(
                    re.search(r["only"], f[k]) for f in files for k in ("filename", "previous_filename") if k in f):
                return r["pinned"]
        real = commit(repo, ctx, pin, path)
        if real != r["pinned"]:   # always: a newest commit typed into `pinned` over an old pin is not one
            raise ValueError(f"the pinned commit is {real}, the row says {r['pinned']}")
        return commit(repo, ctx, path=path)
    if r["probe"] == "tags":
        out = subprocess.run(["git", "-c", "http.userAgent=git", "ls-remote", "--tags", r["read"]],
                             capture_output=True, text=True, timeout=120).stdout
        ids = {}
        for sha, tag in re.findall(r"^(\w+)\s+refs/tags/(\S+)$", out, re.M):
            m = re.fullmatch(r["match"], tag.removesuffix("^{}"))
            if m and (tag.endswith("^{}") or m.group(1) not in ids):   # an annotated tag's own commit comes after it
                ids[m.group(1)] = sha
        pin = re.search(r"\b[0-9a-f]{40}\b", r["at"])
        if pin and r.get("needs") != AHEAD and not r["pinned"].startswith("commit ") and key(r["pinned"]) not in map(key, ids):
            raise ValueError(f"no release {r['pinned']}: the tree pins commit {pin.group(0)}")
        for v, sha in ids.items():
            if pin and key(v) == key(r["pinned"]) and sha != pin.group(0):
                raise ValueError(f"release {v} is commit {sha}, the tree pins {pin.group(0)}")
        got = [v.replace("_", ".").replace("-", ".") for v in ids]
    else:
        got = re.findall(r["match"], get(r["read"], ctx).decode(errors="replace"))
    return max(got, key=key) if got else None


def refresh(ctx, root: Path) -> int:
    """fetches, and writes outside.json; an upstream that did not answer, or answered with less than before, keeps its
    old answer and is red until it does answer"""
    new, silent = {}, 0
    for r in load()[0]:
        old = {k: r[k] for k in ("latest", "asked", "failed")}
        try:
            v = ask(r, ctx, root)
            if v and r["probe"] in ("tags", "page") and r["latest"] and newer(r["latest"], v):
                raise ValueError(f"answered {v}, less than the saved {r['latest']}")
        except Exception as e:  # noqa: BLE001
            v = None
            print(f"  {r['name']}: {e}")
        if v is None:
            silent += 1
            print(f"NO ANSWER {r['name']}: {r['read']}")
        elif v != r["latest"]:
            print(f"  {r['name']}: latest {r['latest'] or 'not asked before'} -> {v}")
        new[r["name"]] = {**answer(old, v), "of": question(r)}
    write_answers(ANSWERS, new)
    print(f"{ANSWERS.name} refreshed, {silent} upstream(s) without an answer")
    return 1 if silent else 0


def markdown(root: Path) -> str:
    rows, _ = load()
    L = ["# PINS: outside things the tree pins that are not crates", "",
         "Written by `tools/deps-audit/run.py --outside-md` from `tools/deps-audit/outside.toml`; change that file, not this one.",
         f"Upstreams asked {min(r['asked'] for r in rows)} or later. Line numbers are as at the writing. Crates are in `docs/dev/DEPS.md`.", "",
         "| name | pinned | where | source, and address read | how the bytes are pinned | latest stable | state |",
         "|---|---|---|---|---|---|---|"]
    for r in rows:
        body = (root / r["file"]).read_text(errors="replace")
        i = body.find(r["at"])
        line = body.count("\n", 0, i) + 1 if i >= 0 else "?"
        latest = ("commit " if r.get("probe") == "head" else "") + r["latest"]
        state, words = judge(root, r)
        if state == "held":
            state = f"held since {r['since']} until {r['until']}: {r['held']} ({r['releases']})"
        elif state != "current":
            state = f"**{state}**: {words}"
        cells = (r["name"], r["pinned"], f"`{r['file']}:{line}`", r["read"], r.get("how", ""), latest, state)
        L.append("| " + " | ".join(c.replace("|", "\\|") for c in cells) + " |")
    return "\n".join(L) + "\n"
