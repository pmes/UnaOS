"""OUTSIDE pins (SR10820): the outside things the tree pins that are not crates. See outside.toml's head."""
from __future__ import annotations

import re
import subprocess
import time
import tomllib
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
TABLE = HERE / "outside.toml"
MD = Path("docs/dev/evidence/deps/PINS.md")


def key(v: str) -> tuple:
    """every number in the version, in order; a pre-release word after them sorts below the release"""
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


def held(r: dict) -> bool:
    return bool(r.get("reason") and r.get("ledger") and r.get("until") and not newer(r["latest"], r["until"]))


def judge(root: Path, r: dict) -> str | None:
    """the row's fault, or None"""
    p = root / r["file"]
    if not p.exists():
        return f"{r['file']} is gone"
    if r["at"] not in p.read_text(errors="replace"):
        return f"`{r['at']}` is not in {r['file']}: the pin moved and its row did not"
    if "probe" not in r:
        return None if r.get("none") else "no probe and no `none` reason"
    if not r.get("latest"):
        return "no `latest`: run --refresh-outside"
    # `commit <id>`: a commit older than the release `latest` names
    if (r["pinned"].startswith("commit ") or newer(r["latest"], r["pinned"])) and not held(r):
        return f"pinned {r['pinned']}, latest stable {r['latest']}"
    return None


def check(root: Path, table: Path = TABLE) -> int:
    """offline; prints one line per fault and the summary, returns the count"""
    rows, bad = load(table).get("outside", []), 0
    for r in rows:
        why = judge(root, r)
        if why:
            bad += 1
            print(f"OUTSIDE {r['name']}: {why}")
    if not rows:
        bad = 1
        print("OUTSIDE: the table is empty")
    print(f"deps-audit --check (outside): {len(rows)} pins, {bad} failing")
    return bad


def ask(r: dict, ctx) -> str | None:
    """the newest version the row's upstream offers"""
    if r["probe"] == "tags":
        out = subprocess.run(["git", "-c", "http.userAgent=git", "ls-remote", "--tags", "--refs", r["read"]],
                             capture_output=True, text=True, timeout=120).stdout
        got = [m.group(1) for t in re.findall(r"refs/tags/(\S+)", out) if (m := re.fullmatch(r["match"], t))]
    else:
        req = urllib.request.Request(r["read"], headers={"User-Agent": "deps-audit"})
        with urllib.request.urlopen(req, context=ctx, timeout=60) as f:
            got = re.findall(r["match"], f.read().decode(errors="replace"))
    return max(got, key=key).replace("_", ".") if got else None


def refresh(ctx, table: Path = TABLE) -> int:
    """the only part that fetches: rewrites `latest` and `asked`; a row whose upstream did not answer keeps its value"""
    text, silent = table.read_text(), 0
    for r in load(table).get("outside", []):
        if "probe" not in r:
            continue
        try:
            v = ask(r, ctx)
        except Exception as e:  # noqa: BLE001
            v = None
            print(f"  {r['name']}: {e}")
        if v is None:
            silent += 1
            print(f"NO ANSWER {r['name']}: {r['read']}")
        elif v != r.get("latest"):
            print(f"  {r['name']}: latest {r.get('latest')} -> {v}")
            i = text.index(f'name = "{r["name"]}"\n')
            j = text.find("\n[[outside]]", i)
            j = len(text) if j < 0 else j
            text = text[:i] + re.sub(r'(?m)^latest = ".*"$', f'latest = "{v}"', text[i:j], count=1) + text[j:]
    if not silent:
        text = re.sub(r'(?m)^asked = ".*"$', f'asked = "{time.strftime("%Y-%m-%d", time.gmtime())}"', text, count=1)
    table.write_text(text)
    print(f"outside.toml refreshed, {silent} upstream(s) without an answer")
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
        latest = r.get("latest", "")
        if "probe" not in r:
            state = "nothing newer to look for: " + r["none"]
        elif held(r) and newer(latest, r["pinned"]):
            state = f"waits ({r['ledger']}): {r['reason']}"
        elif judge(root, r):
            state = "**behind**"
        else:
            state = "ahead of the last release" if newer(r["pinned"], latest) else "current"
        cells = (r["name"], r["pinned"], f"`{r['file']}:{line}`", r["read"], r.get("how", ""), latest, state)
        L.append("| " + " | ".join(c.replace("|", "\\|") for c in cells) + " |")
    return "\n".join(L) + "\n"
