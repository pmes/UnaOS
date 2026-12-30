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
MD = Path("docs/dev/evidence/deps/PINS.md")


def key(v: str) -> tuple:
    """every number in the version, in order; a pre-release word after them sorts below the release"""
    if re.fullmatch(r"20\d\d[a-z]", v):   # the time zone database: 2026f
        v = f"{v[:4]}.{ord(v[4]) - 96}"
    v = v.replace("-errata", ".")          # AV1's specification: 1.0.0-errata1
    m = re.search(r"\d+(?:[._-]\d+)*", v)
    if not m:
        return ()
    pre = re.match(r"-?(alpha|beta|rc|dev|init)", v[m.end():])
    nums = tuple(int(n) for n in re.split(r"[._-]", m.group(0)))
    return nums + (0,) * (6 - len(nums)) + ((-1,) if pre else (0,))


def newer(a: str, b: str) -> bool:
    return key(a) > key(b)


def load(table: Path = TABLE) -> dict:
    return tomllib.loads(table.read_text())


MAX_AGE = 30          # days a refresh stays good; after that the gate is red until the next one
AHEAD = "a stable release"   # held because the tree is past the newest stable release: a downgrade is never made
NEEDS = ("a real machine", "the owner's files", "a missing SDK", AHEAD)   # the only reasons a pin may be held
REFRESH = "run tools/deps-audit/run.py --refresh"


def hold_fault(r: dict) -> str | None:
    """a held row must say why, what it needs, who releases it and since when"""
    if r.get("needs") not in NEEDS:
        return f"held, and `needs` is not one of {', '.join(NEEDS)}"
    for k, what in (("held", "reason"), ("releases", "name of who releases it")):
        if not str(r.get(k) or "").strip():
            return f"held without a {what}"
    if not re.fullmatch(r"\d{4}-\d\d-\d\d", str(r.get("since", ""))):
        return "held without a date (`since`)"
    return None


def hold_line(name: str, pinned: str, latest: str, r: dict) -> str:
    return f"HELD {name}: pinned {pinned}, latest {latest or 'not asked'}; since {r['since']}: {r['held']} ({r['releases']})"


def age_fault(t: dict, what: str) -> str | None:
    """a table of answers is good only while its last whole refresh is recent"""
    if t.get("failed"):
        return f"{what}: the last refresh failed ({t['failed']}); {REFRESH}"
    try:
        days = (date.today() - date.fromisoformat(t.get("asked", ""))).days
    except ValueError:
        return f"{what}: no date of a refresh; {REFRESH}"
    if days < 0:
        return f"{what}: last refreshed {t['asked']}, a day that has not come; {REFRESH}"
    if days > MAX_AGE:
        return f"{what}: last refreshed {t['asked']}, {days} days ago (more than {MAX_AGE}); {REFRESH}"
    return None


def behind(r: dict) -> str | None:
    latest = r.get("latest")
    if not latest:
        return f"no answer saved; {REFRESH}"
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


def judge(root: Path, r: dict) -> tuple[str, str]:
    """('current' | 'behind' | 'held' | 'fault', the words)"""
    p = root / r["file"]
    if not p.exists():
        return "fault", f"{r['file']} is gone"
    if r["at"] not in p.read_text(errors="replace"):
        return "fault", f"`{r['at']}` is not in {r['file']}: the pin moved and its row did not"
    if any(k in r for k in ("held", "needs", "releases", "since")):
        why = hold_fault(r)
        if not why and r["needs"] == AHEAD:   # over as soon as a stable release has caught up
            if not r.get("latest"):
                why = f"no answer saved; {REFRESH}"
            elif not newer(r["pinned"], r["latest"]):
                return "behind", f"held at {r['pinned']} until a stable release reached it: {r['latest']} has"
        return ("fault", why) if why else ("held", hold_line(r["name"], r["pinned"], r.get("latest", ""), r))
    if r.get("probe") not in ("tags", "page", "head", "bytes"):
        return "fault", "no way to ask for a newer one (`probe`), and not held"
    why = behind(r)
    return ("behind", why) if why else ("current", "")


def check(root: Path, table: Path = TABLE) -> tuple[int, int]:
    """offline; prints a line for each fault, late pin and held pin; returns (failing, held)"""
    t = load(table)
    rows, bad, held = t.get("outside", []), 0, 0
    why = age_fault(t, table.name)
    if why:
        bad += 1
        print(f"STALE {why}")
    for r in rows:
        state, words = judge(root, r)
        if state == "held":
            held += 1
            print(words)
        elif state != "current":
            bad += 1
            print(f"OUTSIDE {r['name']}: {words}")
    if not rows:
        bad += 1
        print("OUTSIDE: the table is empty")
    print(f"deps-audit --check (outside): {len(rows)} pins, {bad} failing, {held} held")
    return bad, held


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
        real = commit(repo, ctx, re.search(r"[0-9a-f]{12,40}", r["at"]).group(0), path)
        if real != r["pinned"]:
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
        for v, sha in ids.items():
            if pin and key(v) == key(r["pinned"]) and sha != pin.group(0):
                raise ValueError(f"release {v} is commit {sha}, the tree pins {pin.group(0)}")
        got = [v if "errata" in v else v.replace("_", ".").replace("-", ".") for v in ids]
    else:
        got = re.findall(r["match"], get(r["read"], ctx).decode(errors="replace"))
    return max(got, key=key) if got else None


def refresh(ctx, root: Path, table: Path = TABLE) -> int:
    """fetches: rewrites `latest`, `asked` and `failed`; an upstream that did not answer, or answered with less than
    before, keeps its value and turns the gate red until a whole refresh passes"""
    text, silent = table.read_text(), []
    for r in load(table).get("outside", []):
        if "probe" not in r:
            continue
        try:
            v = ask(r, ctx, root)
            if v and r["probe"] in ("tags", "page") and r.get("latest") and newer(r["latest"], v):
                raise ValueError(f"answered {v}, less than the saved {r['latest']}")
        except Exception as e:  # noqa: BLE001
            v = None
            print(f"  {r['name']}: {e}")
        if v is None:
            silent.append(r["name"])
            print(f"NO ANSWER {r['name']}: {r['read']}")
        elif v != r.get("latest"):
            print(f"  {r['name']}: latest {r.get('latest')} -> {v}")
            i = text.index(f'name = "{r["name"]}"\n')
            j = text.find("\n[[outside]]", i)
            j = len(text) if j < 0 else j
            body = text[i:j]
            if "latest" in r:
                body = re.sub(r'(?m)^latest = ".*"$', f'latest = "{v}"', body, count=1)
            else:
                body = re.sub(r'(?m)^(pinned = .*)$', lambda m: f'{m.group(1)}\nlatest = "{v}"', body, count=1)
            text = text[:i] + body + text[j:]
    today = date.today().isoformat()
    if not silent:
        text = re.sub(r'(?m)^asked = ".*"$', f'asked = "{today}"', text, count=1)
    text = re.sub(r'(?m)^failed = ".*"$', f'failed = "{f"{today}: " + ", ".join(silent) if silent else ""}"', text, count=1)
    table.write_text(text)
    print(f"outside.toml refreshed, {len(silent)} upstream(s) without an answer")
    return 1 if silent else 0


def markdown(root: Path) -> str:
    t = load()
    L = ["# PINS: outside things the tree pins that are not crates", "",
         "Written by `tools/deps-audit/run.py --outside-md` from `tools/deps-audit/outside.toml`; change that file, not this one.",
         f"Upstreams asked {t['asked']}. Line numbers are as at the writing. Crates are in `docs/dev/DEPS.md`.", "",
         "| name | pinned | where | source, and address read | how the bytes are pinned | latest stable | state |",
         "|---|---|---|---|---|---|---|"]
    for r in t["outside"]:
        body = (root / r["file"]).read_text(errors="replace")
        i = body.find(r["at"])
        line = body.count("\n", 0, i) + 1 if i >= 0 else "?"
        latest = ("commit " if r.get("probe") == "head" else "") + r.get("latest", "")
        state, words = judge(root, r)
        if state == "held":
            state = f"held since {r['since']}: {r['held']} ({r['releases']})"
        elif state != "current":
            state = f"**{state}**: {words}"
        cells = (r["name"], r["pinned"], f"`{r['file']}:{line}`", r["read"], r.get("how", ""), latest, state)
        L.append("| " + " | ".join(c.replace("|", "\\|") for c in cells) + " |")
    return "\n".join(L) + "\n"
