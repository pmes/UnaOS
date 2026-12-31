#!/usr/bin/env python3
"""DEPS audit (SR31, R83; LAWS §Dependencies).

Walks every Cargo.toml in the tree, compares each third-party dependency with the latest
stable (and newer pre-release) that the last refresh saved, reads the version each
workspace's Cargo.lock actually resolved, classifies the crate as UTILITY or CHICKEN-WIRE
(tools/deps-audit/classify.toml), and writes docs/dev/DEPS.md.

    run.py --refresh       THE ONLY PART THAT FETCHES (SR10829): asks crates.io and every upstream
                           in outside.toml, and saves the answers and the date in crates.json and
                           outside.json. One that does not answer makes the gate red until a
                           whole refresh passes.
    run.py                 write docs/dev/DEPS.md
    run.py --check         gate, offline: exit 1 when a crate is behind latest stable beyond --policy
                           (default `any`) and not held in tools/deps-audit/pins.toml, when an outside
                           pin is (outside.toml: toolchain, C sources, fonts, firmware, data), or
                           when the saved answers are older than outside.MAX_AGE days. Held pins are printed.
    run.py --policy major  only a semver-incompatible lag fails the gate
    run.py --stdout        print the report instead of writing DEPS.md
    run.py --outside-md    write docs/dev/evidence/deps/PINS.md from outside.toml

Policy `any` fails a row when EITHER the declared requirement does not admit the
latest stable (a manifest edit is owed) OR the workspace lockfile resolved an
older version than the latest stable (a `cargo update` is owed).
"""
from __future__ import annotations

import argparse
import fnmatch
import json
import os
import re
import ssl
import subprocess
import sys
import tomllib
from dataclasses import dataclass, field
from datetime import date, timedelta
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.dont_write_bytecode = True  # no __pycache__ beside the tool
import outside  # noqa: E402  (SR10820: the pins that are not crates)

ROOT = HERE.parent.parent
SAVED = HERE / "crates.json"   # the last refresh's answers: {"asked", "failed", "crates": {name: [stable, pre]}}
OUT = ROOT / "docs" / "dev" / "DEPS.md"
SKIP_DIRS = {"target", ".git", ".claude", "node_modules", "envytools"}
SECTIONS = ("dependencies", "dev-dependencies", "build-dependencies")

# ----------------------------------------------------------------------------- semver


@dataclass(frozen=True, order=True)
class Ver:
    major: int
    minor: int
    patch: int
    pre: tuple = ()  # () sorts AFTER any pre-release: handled in key()
    raw: str = field(default="", compare=False)

    @staticmethod
    def parse(s: str) -> "Ver | None":
        m = re.fullmatch(r"(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?", s.strip())
        if not m:
            return None
        pre = ()
        if m.group(4):
            pre = tuple((0, int(p), "") if p.isdigit() else (1, 0, p) for p in m.group(4).split("."))
        return Ver(int(m.group(1)), int(m.group(2)), int(m.group(3)), pre, s.strip())

    @property
    def is_pre(self) -> bool:
        return bool(self.pre)

    def key(self):
        # a release outranks its own pre-releases
        return (self.major, self.minor, self.patch, 0 if self.pre else 1, self.pre)

    def __str__(self):
        return self.raw or f"{self.major}.{self.minor}.{self.patch}"


def _partial(s: str):
    parts = s.strip().split(".")
    nums = []
    pre = ""
    for i, p in enumerate(parts):
        if p in ("*", "x", "X"):
            break
        if "-" in p and i == len(parts) - 1 or (i < 3 and "-" in p):
            p, pre = p.split("-", 1)
            pre = "-" + ".".join([pre] + parts[i + 1:])
            nums.append(int(p))
            break
        nums.append(int(p))
    return nums, pre


def _cmp_ver(nums, pre):
    full = nums + [0] * (3 - len(nums))
    return Ver.parse(".".join(map(str, full[:3])) + pre)


def compat_upper(nums):
    """exclusive upper bound of a caret requirement with these leading numbers"""
    n = nums + []
    if len(n) == 1:
        return Ver(n[0] + 1, 0, 0)
    if n[0] > 0:
        return Ver(n[0] + 1, 0, 0)
    if len(n) == 2:
        return Ver(0, n[1] + 1, 0)
    if n[1] > 0:
        return Ver(0, n[1] + 1, 0)
    return Ver(0, 0, n[2] + 1)


def req_matches(req: str, v: Ver) -> bool:
    """cargo's requirement semantics, enough for every form used in this tree"""
    if req.strip() in ("", "*"):
        return not v.is_pre
    for clause in req.split(","):
        c = clause.strip()
        m = re.match(r"(\^|~|=|>=|<=|>|<)?\s*(.*)", c)
        op, body = m.group(1) or "^", m.group(2)
        nums, pre = _partial(body)
        lo = _cmp_ver(nums, pre)
        k = v.key()
        if op in ("^", "~"):
            if op == "^":
                hi = compat_upper(nums)
            else:
                hi = Ver(nums[0] + 1, 0, 0) if len(nums) == 1 else Ver(nums[0], nums[1] + 1, 0)
            if not (lo.key() <= k < hi.key()):
                return False
        elif op == "=":
            if len(nums) == 3:
                if k != lo.key():
                    return False
            else:
                hi = compat_upper(nums) if len(nums) == 1 else Ver(nums[0], nums[1] + 1, 0)
                if not (lo.key() <= k < hi.key()):
                    return False
        elif op == ">=" and not k >= lo.key():
            return False
        elif op == ">" and not k > lo.key():
            return False
        elif op == "<" and not k < lo.key():
            return False
        elif op == "<=" and not k <= lo.key():
            return False
        # a pre-release only matches a requirement that names a pre-release of the same triple
        if v.is_pre and not (pre and (lo.major, lo.minor, lo.patch) == (v.major, v.minor, v.patch)):
            return False
    return True


def bump_kind(old: Ver, new: Ver) -> str:
    """'major' when the move is semver-incompatible (cargo's caret rule), else 'minor'/'patch'"""
    if old.key() >= new.key():
        return "none"
    if old.major != new.major or (old.major == 0 and old.minor != new.minor) or (
        old.major == 0 and old.minor == 0 and old.patch != new.patch
    ):
        return "major"
    return "minor" if old.minor != new.minor else "patch"


# ----------------------------------------------------------------------------- crates.io


def _ssl_ctx():
    for var in ("SSL_CERT_FILE", "REQUESTS_CA_BUNDLE", "CURL_CA_BUNDLE"):
        p = os.environ.get(var)
        if p and os.path.exists(p):
            return ssl.create_default_context(cafile=p)
    return ssl.create_default_context()


def index_path(name: str) -> str:
    n = name.lower()
    if len(n) <= 2:
        return f"{len(n)}/{n}"
    if len(n) == 3:
        return f"3/{n[0]}/{n}"
    return f"{n[:2]}/{n[2:4]}/{n}"


def ask_crate(name: str, ctx) -> list[str | None]:
    """[latest stable, latest pre-release when newer] from crates.io's sparse index; yanked releases do not count"""
    vs = [v for ln in outside.get(f"https://index.crates.io/{index_path(name)}", ctx).decode().splitlines() if ln.strip()
          for j in [json.loads(ln)] if not j.get("yanked") and (v := Ver.parse(j["vers"]))]
    stable = max((v for v in vs if not v.is_pre), key=Ver.key, default=None)
    pre = max((v for v in vs if v.is_pre and (stable is None or v.key() > stable.key())), key=Ver.key, default=None)
    if stable is None and pre is None:
        raise ValueError("no release in the index")
    return [str(stable) if stable else None, str(pre) if pre else None]


def refresh_crates(ctx) -> int:
    """fetches, and writes crates.json; a crate that did not answer keeps its saved answer and is red until it does"""
    old, new, silent = outside.read_answers(SAVED)[0], {}, 0
    for name in sorted({u.crate for u in collect()}, key=str.lower):
        was = old.get(name)
        try:
            stable, pre = ask_crate(name, ctx)
        except Exception as e:  # noqa: BLE001
            silent += 1
            print(f"NO ANSWER {name}: {e}")
            new[name] = outside.answer(was, None)
        else:
            new[name] = outside.answer(was, stable or "", pre=pre or "")
            if was and was["latest"] != new[name]["latest"]:
                print(f"  {name}: latest {was['latest']} -> {stable}")
    outside.write_answers(SAVED, new)
    print(f"{SAVED.name} refreshed, {len(new)} crates, {silent} without an answer")
    return 1 if silent else 0


# ----------------------------------------------------------------------------- tree walk


@dataclass
class Use:
    crate: str          # crates.io name
    consumer: str       # package name of the manifest
    manifest: str       # repo-relative path
    section: str        # dependencies / dev-dependencies / build-dependencies (+ target cfg)
    req: str
    optional: bool
    workspace: str | None  # repo-relative workspace root dir, None = orphan manifest
    locked: list[Ver] = field(default_factory=list)


def manifests() -> list[Path]:
    out = []
    for dp, dns, fns in os.walk(ROOT):
        dns[:] = sorted(d for d in dns if d not in SKIP_DIRS)
        if "Cargo.toml" in fns:
            out.append(Path(dp) / "Cargo.toml")
    return sorted(out)


def _member(ws_dir: Path, ws: dict, crate_dir: Path) -> str:
    """'member', 'excluded' (cargo keeps looking upward) or 'outside'"""
    if crate_dir == ws_dir:
        return "member"
    rel = crate_dir.relative_to(ws_dir).as_posix()
    for ex in ws.get("exclude", []):
        if rel == ex or rel.startswith(ex.rstrip("/") + "/"):
            return "excluded"
    return "member" if any(fnmatch.fnmatch(rel, m) for m in ws.get("members", [])) else "outside"


def workspace_of(path: Path, tomls: dict[Path, dict]) -> Path | None:
    d = path.parent
    for anc in [d, *d.parents]:
        t = tomls.get(anc / "Cargo.toml")
        if t is not None and "workspace" in t:
            m = _member(anc, t["workspace"], d)
            if m == "member":
                return anc
            if m == "outside":
                return None  # cargo refuses to build it as is (e.g. a commented-out member)
        if anc == ROOT:
            break
    return None


def parse_lock(p: Path) -> dict[str, list[Ver]]:
    out: dict[str, list[Ver]] = {}
    if not p.exists():
        return out
    t = tomllib.loads(p.read_text())
    for pk in t.get("package", []):
        if str(pk.get("source", "")).startswith(("registry+", "sparse+")):
            v = Ver.parse(pk["version"])
            if v:
                out.setdefault(pk["name"], []).append(v)
    return out


UNSEEN: list[str] = []


def selftest() -> int:
    """GATEREVIEW F12: a git dependency and an unparsable manifest must each be named (no network needed)."""
    global ROOT
    import tempfile
    with tempfile.TemporaryDirectory() as d:
        ROOT = Path(d)
        (ROOT / "a").mkdir(); (ROOT / "b").mkdir()
        (ROOT / "a/Cargo.toml").write_text('[package]\nname="a"\nversion="0.1.0"\n[dependencies]\nleft = { git = "https://x.invalid/l" }\n')
        (ROOT / "b/Cargo.toml").write_text('[package]\nname="b"\n[dependencies]\nserde = \n')
        collect()
        (ROOT / "f").write_text('PIN="1.2.9"\n')
        today, old = date.today().isoformat(), (date.today() - timedelta(days=outside.MAX_AGE + 1)).isoformat()
        row = '[[outside]]\nname = "p"\npinned = "%s"\nfile = "f"\nat = "%s"\n%s\n'
        ahead_by = lambda n: (date.today() + timedelta(days=n)).isoformat()
        end = ahead_by(outside.HOLD_DAYS)
        tags, hold = 'probe = "tags"\n', 'needs = "%s"\nreleases = "the owner"\nsince = "2026-12-30"\nheld = "%s"\n'
        ahead, metal = hold % (outside.AHEAD, "why") + f'until = "{end}"\n', hold % ("a real machine", "why") + f'until = "1.2.10 {end}"\n'
        out = []
        for want, asked, failed, latest, at, more, hand in (
                ((0, 0), today, "", "1.2.9", "1.2.9", tags, ""),                 # current
                ((1, 0), today, "", "1.2.10", "1.2.9", tags, ""),                # behind
                ((1, 0), today, "", "1.2.9", "1.2.8", tags, ""),                 # the pin moved and the row did not
                ((1, 0), old, "", "1.2.9", "1.2.9", tags, ""),                   # its answer is too old
                ((1, 0), "", "", "1.2.9", "1.2.9", tags, ""),                    # its answer has no date
                ((1, 0), today, today, "1.2.9", "1.2.9", tags, ""),              # its upstream was silent
                ((1, 0), today, "", "1.2.9", "1.2.9", tags, "latest"),           # an answer changed by hand
                ((1, 0), today, "", "1.2.9", "1.2.9", tags, "of"),               # the answer to another question
                ((2, 0), today, "", "1.2.9", "1.2.9", tags, "none"),             # an empty file and no answer; one typed into the table does not count
                ((1, 0), today, "", "1.2.9", "1.2.9", 'none = "x"\n', ""),       # exempt by a sentence
                ((0, 1), today, "", "1.2.10", "1.2.9", tags + metal, ""),        # held
                ((1, 1), old, "", "1.2.10", "1.2.9", tags + metal, ""),          # held, and not asked for too long
                ((1, 0), today, "", "1.2.11", "1.2.9", tags + metal, ""),        # a newer one than the hold was judged against
                *(((int(not good), int(good)), today, "", "1.2.10", "1.2.9", tags + hold % ("a real machine", "why") + f'until = "{u}"\n', "")
                  for u, good in (("", False), ("1.2.10", False), (f"1.2 {end}", False),   # no end; a version and no day; not a version there is
                                  (f"1.2.11 {end}", False), (f"9999 {end}", False),        # versions its upstream does not list
                                  ("2027-13-45", False), (ahead_by(outside.HOLD_DAYS + 1), False), (ahead_by(-1), False),
                                  (ahead_by(0), True), (end, True), (f"1.2.10 {end}", True))),
                *(((1, 0), today, "", "1.2.10", "1.2.9", (tags + metal).replace("2026-12-30", s, 1), "") for s in ("2026-13-45", ahead_by(1))),   # `since` no day, or to come
                ((1, 0), today, "", "1.2.10", "1.2.9", tags + metal + 'schedule = "nightly"\n', ""),   # held and on a schedule
                ((1, 0), today, "", "1.2.10", "1.2.9", tags + 'schedule = "nightly"\n', ""),   # a release has no schedule
                ((1, 0), today, "", "1.2.10", "1.2.9", metal, ""),               # held, and nobody can ask
                ((1, 0), today, "", "1.2.10", "1.2.9", tags + hold % ("a real machine", ""), ""),   # held with no reason
                ((1, 0), today, "", "1.2.10", "1.2.9", tags + hold % ("patience", "why"), ""),
                ((1, 0), today, "", "1.2.8", "1.2.9", tags, ""),                 # past the stable release, not held
                ((0, 1), today, "", "1.2.8", "1.2.9", tags + ahead, ""),
                ((1, 0), today, "", "1.2.9", "1.2.9", tags + ahead, ""),         # it caught up
                ((1, 0), today, "", "2026-12-30 aa", "1.2.9", 'probe = "head"\n', "")):   # a newer commit
            t, a = ROOT / "t.toml", ROOT / "a.json"
            t.write_text(row % ("1.2.9", at, more + ('latest = "1.2.9"\nasked = "%s"\n' % today if hand == "none" else "")))
            a.unlink(missing_ok=True)
            q = "another" if hand == "of" else outside.question(outside.load(t, a)[0][0])
            outside.write_answers(a, {} if hand == "none" else {"p": {"latest": "1.2.8" if hand == "latest" else latest, "asked": asked, "failed": failed, "of": q}})
            if hand == "latest":
                a.write_text(a.read_text().replace("1.2.8", latest))
            out.append(outside.check(ROOT, t, a)[:2] == want)
        # a pin and its row must move together: `pinned` or `at` changed after the refresh, and a row whose two disagree
        head, old_id, new_id = 'probe = "head"\n', "a" * 40, "b" * 40
        (ROOT / "f").write_text(f'PIN="1.2.9"\nPIN="1.2.8"\nREV="{old_id}"\nREV="{new_id}"\n')
        was, now, moved = ("2026-01-01 " + "a" * 12, old_id), ("2026-12-30 " + "b" * 12, new_id), "1.2.9"
        for want, asked_as, is_now, more in (
                ((0, 0), now, now, head),
                ((1, 0), was, (now[0], old_id), head),         # the newest commit typed over an old pin
                ((1, 0), was, (was[0], new_id), head),         # the pin moved, `pinned` did not
                ((1, 0), was, now, head),                      # both moved, not asked again
                ((2, 0), (moved, moved), (moved, "1.2.8"), tags),    # the same with a release: not asked again, and they disagree
                ((1, 0), (moved, "1.2.8"), (moved, "1.2.8"), tags)):   # asked again, but the two disagree
            t.write_text(row % (*asked_as, more))
            q = outside.question(outside.load(t, a)[0][0])
            t.write_text(row % (*is_now, more))
            outside.write_answers(a, {"p": {"latest": is_now[0], "asked": today, "failed": "", "of": q}})
            out.append(outside.check(ROOT, t, a)[:2] == want)
        # a nightly: its age in days, whatever the newest one is
        for days, want in ((-1, "fault"), (0, "current"), (27, "current"), (28, "late"), (41, "late"), (42, "behind"), ("2026-13-45", "fault"), ("2026-12", "fault")):
            pin = f"nightly-{days if isinstance(days, str) else ahead_by(-days)}"
            (ROOT / "f").write_text(pin)
            t.write_text(row % (pin, pin, 'probe = "page"\nread = "https://x/channel-rust-nightly.toml"\nschedule = "nightly"\n'))
            q = outside.question(outside.load(t, a)[0][0])
            outside.write_answers(a, {"p": {"latest": today, "asked": today, "failed": "", "of": q}})
            out.append(outside.judge(ROOT, outside.load(t, a)[0][0])[0] == want)
            out.append(outside.check(ROOT, t, a) == (int(want in ("fault", "behind")), 0, int(want == "late")))
        # the refresh itself: the commit in `at` is resolved every time, also when `pinned` is the newest one
        real, outside.commit = outside.commit, lambda repo, ctx, sha="", path="": was[0] if sha.startswith("aaa") else now[0]
        for pin, at, good in ((*now, True), (now[0], old_id, False), (*was, True)):
            r = {"probe": "head", "read": "https://github.com/x/y", "pinned": pin, "at": at}
            try:
                out.append(outside.ask(r, None, ROOT) == now[0] and good)
            except ValueError as e:
                out.append(not good and "the pinned commit is" in str(e))
        outside.commit = real
        # a crate: behind, current, and declared past the newest stable (GATEREVIEW: that one passed without a word)
        for req, stable, n in (("1.2", "2.0.0", 1), ("1.2", "1.3.0", 0), ("2.0.0-rc.1", "1.9.0", 1)):
            r = Row("c", [Use("c", "a", "a/Cargo.toml", "dependencies", req, False, None)], Ver.parse(stable), None, "UTILITY", "")
            r.evaluate("any")
            out.append(len(r.behind) == n)
        # a crate that is held: its hold ends too
        r = Row("c", [], Ver.parse("1.3.0"), None, "UTILITY", "")
        for u, good in ((f"1.3.0 {end}", True), (end, True), (f"1.3 {end}", False), (f"1.2.0 {end}", False), (f"1.4.0 {end}", False), (ahead_by(-1), False)):
            p = {"crate": "c", "needs": "a missing SDK", "held": "why", "releases": "the owner", "since": today, "until": u}
            out.append(bool(pinned(r, [p])) == good)
    if wrong := [i for i, good in enumerate(out) if not good]:
        print(f"deps-audit selftest: wrong cells, counted from 0: {wrong} of {len(out)}")
    ok = all(out) and any("git dependency" in u for u in UNSEEN) and any("unparsable" in u for u in UNSEEN)
    print(f"deps-audit selftest: {UNSEEN} -> {'PASS' if ok else 'FAIL'}")
    return 0 if ok else 1


def collect() -> list[Use]:
    tomls = {}
    for m in manifests():
        try:
            tomls[m] = tomllib.loads(m.read_text())
        except tomllib.TOMLDecodeError as e:
            print(f"deps-audit: {m}: {e}", file=sys.stderr)
            UNSEEN.append(f"{m.relative_to(ROOT).as_posix()}: unparsable manifest ({e})")  # GATEREVIEW F12
    locks: dict[Path, dict] = {}
    uses: list[Use] = []
    for m, t in tomls.items():
        rel = m.relative_to(ROOT).as_posix()
        pkg = t.get("package", {}).get("name") or f"[workspace {m.parent.relative_to(ROOT).as_posix() or '.'}]"
        ws = workspace_of(m, tomls)
        wsd = ws.relative_to(ROOT).as_posix() if ws else None
        if ws is not None and ws not in locks:
            locks[ws] = parse_lock(ws / "Cargo.lock")
        wsdeps = tomls.get(ws / "Cargo.toml", {}).get("workspace", {}).get("dependencies", {}) if ws else {}

        tables = [(s, t.get(s, {})) for s in SECTIONS]
        for cfg, tt in t.get("target", {}).items():
            tables += [(f"{s} [{cfg}]", tt.get(s, {})) for s in SECTIONS]
        tables.append(("workspace.dependencies", t.get("workspace", {}).get("dependencies", {})))
        for sec, table in tables:
            for key, spec in table.items():
                if isinstance(spec, str):
                    spec = {"version": spec}
                if spec.get("workspace"):
                    base = wsdeps.get(key, {})
                    base = {"version": base} if isinstance(base, str) else dict(base)
                    base.update({k: v for k, v in spec.items() if k != "workspace"})
                    spec = base
                if "git" in spec:  # GATEREVIEW F12: a git dependency has no index row to lag — it was invisible
                    UNSEEN.append(f"{rel}: `{key}` is a git dependency (no crates.io version to audit)")
                if "path" in spec or "git" in spec or "version" not in spec:
                    continue  # in-tree crate (or git pin: none in this tree)
                name = spec.get("package", key)
                u = Use(name, pkg, rel, sec, spec["version"], bool(spec.get("optional")), wsd)
                if ws is not None:
                    u.locked = sorted((v for v in locks[ws].get(name, []) if req_matches(u.req, v)), key=Ver.key)
                uses.append(u)
    return uses


# ----------------------------------------------------------------------------- classify / pins


def load_toml(p: Path) -> dict:
    return tomllib.loads(p.read_text()) if p.exists() else {}


@dataclass
class Row:
    crate: str
    uses: list[Use]
    stable: Ver | None
    pre: Ver | None
    kind: str
    capability: str
    behind: list[str] = field(default_factory=list)  # human reasons this row lags
    lagging: set = field(default_factory=set)        # consumers behind latest stable
    worst: str = "none"

    def evaluate(self, policy: str):
        if self.stable is None:
            return
        for u in self.uses:
            where = f"{u.consumer} ({u.manifest})"
            lo = _cmp_ver(*_partial(u.req.lstrip("^~=<>").split(",")[0])) if u.req.strip() not in ("", "*") else None
            if lo is not None and lo.key() > self.stable.key():
                # past the newest stable: never moved down (LAWS, Dependencies), and never unsaid: it takes a pin
                self.behind.append(f"{where}: requirement `{u.req}` is past the newest stable, {self.stable}: hold it, needs = \"{outside.AHEAD}\"")
                self.lagging.add(u.consumer)
                self.worst = "ahead"
                continue
            if not req_matches(u.req, self.stable):
                k = bump_kind(lo, self.stable) if lo else "major"
                self.behind.append(f"{where}: requirement `{u.req}` does not admit {self.stable} ({k})")
                self.lagging.add(u.consumer)
                if k == "major" or self.worst != "major":
                    self.worst = k if k != "none" else "major"
            elif policy == "any" and u.locked and max(u.locked, key=Ver.key).key() < self.stable.key():
                self.behind.append(f"{where}: lock resolved {max(u.locked, key=Ver.key)} < {self.stable}")
                self.lagging.add(u.consumer)
                if self.worst == "none":
                    self.worst = "lock"


def build_rows(policy: str) -> list[Row]:
    cls = load_toml(HERE / "classify.toml").get("chicken_wire", {})
    saved = outside.read_answers(SAVED)[0]
    by: dict[str, list[Use]] = {}
    for u in collect():
        by.setdefault(u.crate, []).append(u)
    rows = []
    for name in sorted(by, key=str.lower):
        stable, pre = (Ver.parse(v) if (v := saved.get(name, {}).get(k)) else None for k in ("latest", "pre"))
        c = cls.get(name)
        r = Row(name, by[name], stable, pre, "CHICKEN-WIRE" if c else "UTILITY", (c or {}).get("capability", ""))
        r.evaluate(policy)
        rows.append(r)
    return rows


def pinned(row: Row, pins: list[dict]) -> dict | None:
    for p in pins:
        if p.get("crate") == row.crate:
            if "consumers" in p and not row.lagging <= set(p["consumers"]):
                continue  # the pin covers named consumers only; another one lags
            return None if outside.hold_fault(p, str(row.stable or "")) else p   # a hold that has ended holds nothing
    return None


# ----------------------------------------------------------------------------- report


def md_escape(s: str) -> str:
    return s.replace("|", "\\|")


def render(rows: list[Row]) -> str:
    cls = load_toml(HERE / "classify.toml").get("chicken_wire", {})
    pins = load_toml(HERE / "pins.toml").get("pin", [])
    try:
        sha = subprocess.run(["git", "-C", str(ROOT), "rev-parse", "--short", "HEAD"], capture_output=True, text=True).stdout.strip()
    except OSError:
        sha = "?"
    nuses = sum(len(r.uses) for r in rows)
    nman = len({u.manifest for r in rows for u in r.uses})
    cw = [r for r in rows if r.kind == "CHICKEN-WIRE"]
    lag = [r for r in rows if r.behind]
    L = []
    L.append("# DEPS — every third-party dependency in the tree\n")
    L.append("Generated by `tools/deps-audit/run.py` (SR31; R83; LAWS §Dependencies). **Do not hand-edit**: change")
    L.append("`tools/deps-audit/classify.toml` (chicken-wire verdicts) or `tools/deps-audit/pins.toml` (rows that must")
    L.append("are held, each with a reason, a date and who releases it) and rerun. The gate is `tools/deps-audit/run.py --check`.\n")
    L.append(f"Tree at `{sha}`, index read {min(a['asked'] for a in outside.read_answers(SAVED)[0].values())} or later. {len(rows)} crates.io crates, "
             f"{nuses} declarations across {nman} manifests; {len(cw)} CHICKEN-WIRE, {len(rows) - len(cw)} UTILITY; "
             f"{len(lag)} behind latest stable ({sum(1 for r in lag if pinned(r, pins))} of them held).\n")
    L.append("Columns: **declared** is the manifest requirement (several when consumers differ); **locked** is what the")
    L.append("consumer's workspace `Cargo.lock` resolved (`—` = optional/target-gated dep not in the lock, or a manifest")
    L.append("outside any workspace); **stable** / **pre** are crates.io's latest non-yanked release and newer pre-release;")
    L.append("**delta** is `=` when every declaration admits and every lock holds the latest stable, `lock` when only a")
    L.append("`cargo update` is owed, `minor`/`major` when a manifest edit is owed (`major` = semver-incompatible).")
    L.append("Only the crates a manifest names are here; what those crates bring in themselves is in the lock files and is not audited.\n")
    L.append("## Inventory\n")
    L.append("| crate | kind | declared | locked | stable | pre | delta | consumers |")
    L.append("|---|---|---|---|---|---|---|---|")
    for r in rows:
        decl = sorted({u.req for u in r.uses})
        locked = sorted({str(max(u.locked, key=Ver.key)) for u in r.uses if u.locked})
        cons = sorted({u.consumer + (" (dev)" if u.section.startswith("dev") else " (build)" if u.section.startswith("build") else "") for u in r.uses})
        delta = {"none": "=", "lock": "lock"}.get(r.worst, r.worst)
        if pinned(r, pins) and r.behind:
            delta += " (held)"
        L.append(f"| `{r.crate}` | {r.kind} | {md_escape(', '.join(decl))} | {', '.join(locked) or '—'} | "
                 f"{r.stable or '?'} | {r.pre or ''} | {delta} | {', '.join(cons)} |")
    L.append("\n## Chicken-wire table\n")
    L.append("A crate is CHICKEN-WIRE when it does the work of a capability UnaOS claims (R83). Verdicts: **CUT** — the")
    L.append("UnaOS core that replaces it is an open arc; **OWED** — no arc yet, the proposed arc and crate are named;")
    L.append("**NOT WANTED** — UnaOS will not replace it, and why. Each row is meant to become a ledger row.\n")
    L.append("No crate in the tree demuxes MP4/WebM or decodes compressed audio or video today, so PLAYBACK SR26")
    L.append("(`demux_core`) and AUDIOCODEC SR30 (`audio_core`) replace no row here: they are greenfield. AVCODEC SR24")
    L.append("(`av1_core`) is named on the `image` row (AVIF), the one place an AV1 codec enters the lock (rav1e, an")
    L.append("encoder, through `image`'s default `avif` feature).\n")
    by_v = {}
    for r in cw:
        by_v[cls[r.crate]["verdict"]] = by_v.get(cls[r.crate]["verdict"], 0) + 1
    L.append("Counts: " + ", ".join(f"{k} {v}" for k, v in sorted(by_v.items())) + ".\n")
    L.append("| crate | capability | consumers | verdict | UnaOS replacement |")
    L.append("|---|---|---|---|---|")
    for r in cw:
        c = cls[r.crate]
        cons = ", ".join(sorted({u.consumer for u in r.uses}))
        L.append(f"| `{r.crate}` {r.stable or ''} | {md_escape(c['capability'])} | {cons} | **{c['verdict']}** | "
                 f"{md_escape(c.get('replacement', ''))} |")
    L.append("\n## Held (`tools/deps-audit/pins.toml`)\n")
    if not pins:
        L.append("None.\n")
    else:
        L.append("| crate | consumers | since | until | needs | who releases it | reason |")
        L.append("|---|---|---|---|---|---|---|")
        for p in pins:
            L.append(f"| `{p.get('crate')}` | {', '.join(p.get('consumers', [])) or 'all'} | {p.get('since', '')} | {p.get('until', '')} | {p.get('needs', '')} | "
                     f"{md_escape(p.get('releases', ''))} | {md_escape(p.get('held', ''))} |")
    L.append("\n## Rows behind latest stable\n")
    if not lag:
        L.append("None.\n")
    for r in lag:
        p = pinned(r, pins)
        tag = f" — HELD since {p.get('since')}: {p.get('held')} ({p.get('releases')})" if p else ""
        L.append(f"- `{r.crate}` → {r.stable}{md_escape(tag)}")
        for b in r.behind:
            L.append(f"  - {md_escape(b)}")
    L.append("")
    return "\n".join(L)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--policy", choices=("any", "major"), default="any")
    ap.add_argument("--refresh", action="store_true")
    ap.add_argument("--stdout", action="store_true")
    ap.add_argument("--json", action="store_true", help="dump rows as JSON (for tooling)")
    ap.add_argument("--selftest", action="store_true")
    ap.add_argument("--outside-md", action="store_true")
    a = ap.parse_args()
    if a.selftest:
        return selftest()
    if a.refresh:
        ctx = _ssl_ctx()
        return refresh_crates(ctx) | outside.refresh(ctx, ROOT)
    if a.outside_md:
        (ROOT / outside.MD).parent.mkdir(parents=True, exist_ok=True)
        (ROOT / outside.MD).write_text(outside.markdown(ROOT))
        print(f"wrote {outside.MD}")
        return 0
    rows = build_rows(a.policy)
    if a.json:
        print(json.dumps([{"crate": r.crate, "stable": str(r.stable) if r.stable else None,
                           "pre": str(r.pre) if r.pre else None, "kind": r.kind, "worst": r.worst,
                           "behind": r.behind,
                           "uses": [{"consumer": u.consumer, "manifest": u.manifest, "section": u.section,
                                     "req": u.req, "workspace": u.workspace,
                                     "locked": [str(v) for v in u.locked]} for u in r.uses]} for r in rows], indent=1))
        return 0
    if a.check:
        # the gate runs its own self-test: it had a wrong cell for a day and nobody ran it
        t = subprocess.run([sys.executable, __file__, "--selftest"], capture_output=True, text=True)
        if t.returncode:
            print("\n".join((t.stdout + t.stderr).splitlines()[-12:]))
        pins = load_toml(HERE / "pins.toml").get("pin", [])
        saved, why = outside.read_answers(SAVED)
        bad = outside.stale({r.crate: saved.get(r.crate, {}) for r in rows})
        unknown = [r.crate for r in rows if r.stable is None and r.crate in saved]
        if why:
            bad += 1
            print(f"STALE {why}")
        held = 0
        for r in rows:
            p = pinned(r, pins) if r.behind else None
            if p:
                held += 1
                print(outside.hold_line(r.crate, ", ".join(sorted({u.req for u in r.uses})), str(r.stable), p))
            elif r.behind:
                bad += 1
                print(f"BEHIND {r.crate} (latest stable {r.stable}):")
                for b in r.behind:
                    print(f"    {b}")
        for p in pins:
            r = next((r for r in rows if r.crate == p.get("crate")), None)
            if r is None or not r.behind:
                print(f"note: held row for `{p.get('crate')}` is stale — the crate is current or gone")
            if fault := outside.hold_fault(p, str(r.stable or "") if r else ""):
                print(f"PIN {p.get('crate')}: {fault}")
                bad += not (r and r.behind)   # one that is behind is counted above
        for u in UNSEEN:
            print(f"UNAUDITED {u}")
            bad += 1
        if unknown:
            print(f"UNRESOLVED (no stable release): {', '.join(unknown)}")
            bad += len(unknown)
        bad_out, held_out, warned = outside.check(ROOT)
        red = bad + bad_out or t.returncode
        # the last line is what `./arroyo gates` shows
        print(f"deps-audit: {bad + bad_out} red ({bad} crates, {bad_out} outside pins), {warned} warned, {held + held_out} held; "
              f"self-test {'ok' if t.returncode == 0 else 'FAILED'} -> {'FAIL' if red else 'PASS'}")
        return 1 if red else 0
    text = render(rows)
    if a.stdout:
        print(text)
    else:
        OUT.write_text(text)
        print(f"wrote {OUT.relative_to(ROOT)} ({len(rows)} crates)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
