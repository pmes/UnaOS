#!/usr/bin/env python3
"""
orin-specscore.py — score a jetson capture against a witness spec AND say, for
every rule, whether that rule COULD have fired on the image the capture came from.

WHY THIS EXISTS.  `mbench.py --replay` already prints a per-rule verdict table and
is the semantics of record; this tool does not re-implement any of it (it imports
mbench and feeds the same `Directive` objects, so the two can never drift).  What
mbench cannot say is the thing that matters most on a spec this large:

    a rule that CANNOT FIRE is indistinguishable, in mbench's table, from a rule
    that passed.

`FORBID \\[wedge4\\] preempt-in-section core=[0-9]+` prints `✅ 0 hits` on every
capture ever taken -- not because the invariant held, but because the literal
`preempt-in-section` is not in the image's `.rodata` at all.  Sixteen such rows
read as sixteen passes.  That is coverage claimed and not held, and this tree has
shipped that failure class before.

So this tool adds ONE column.  It is measured from TWO artifacts, because neither
alone can answer the question:

    the SOURCE says what text this kernel is CAPABLE of printing -- every format
    string, minus its `{}` fields, is a set of `.rodata` chunks;
    the IMAGE says which of those sites SURVIVED the build.

A rule is reachable exactly when some format string that can produce its text has
its fingerprint -- its longest literal chunk -- in the image.  Four classes:

    IMG      every literal run of the pattern is contiguous in the image.  The
             rule can fire and `strings` can confirm it.

    WIRE     a run is not contiguous in the image, but a format string that CAN
             compose it is.  `live=FROZEN` is not in `.rodata` because the
             emitter is `live={}` with `"LIVE"`/`"FROZEN"` chosen at print time
             (`display_tegra.rs`), so that string exists ONLY ON THE WIRE.  The
             rule can fire; `strings` will never show it, and hunting for it with
             `strings` and concluding the image is broken is a trap this column
             exists to close.

    DEAD     a format string that could produce the text exists in the SOURCE,
             but no such site is in THIS image: the feature that emits it was not
             compiled in.  The rule cannot fire on this image.

    FOREIGN  no format string in the kernel source can put this text on the wire
             at all.  Either it comes from somewhere else (firmware and
             bootloader lines are not in `kernel.elf` by construction), or the
             source has moved away from the shape the rule was written against.
             The second case is sometimes DELIBERATE -- a FORBID keyed on a
             PRE-fold wire shape is a stale-image detector, and being unmatchable
             by a current image IS its assertion -- so FOREIGN is a READ-THIS
             class, not automatically a defect.

DEAD or FOREIGN on a FORBID is not a false red; it is simply not coverage, and a
clean row there means nothing.  On a REQUIRE it is worse: the rule will red a
healthy boot on CONFIGURATION rather than on behaviour.  Both are reported; only
a rule that scored nothing BECAUSE nothing could score it moves the exit code.

VERDICT.  The capture verdict is mbench's, unchanged, and this tool never turns a
FAIL into a PASS.  It adds one code:

    0 PASS   1 FAIL   2 usage/spec error   3 TRUNCATED   (all mbench's)
    4 PASS-BUT-VACUOUS -- the capture passed, but at least one FAILABLE rule
      (REQUIRE/FORBID) could not have fired on this image, so the pass is not the
      coverage the table appears to claim.  `--no-coverage-gate` restores the
      plain mbench code.

Typical use, the moment a capture lands:

    scripts/orin-specscore.py ~/jetson-serial.log \\
        --spec scripts/specs/jetson-sync1.spec \\
        --image ~/unaos-bench/flash/orin/conwin1-20260901T0031Z-93825ea/

`--image` accepts the staged flash directory (it finds `kernel.elf`) or the ELF
itself.  Without `--image` the tool is exactly `mbench --replay` plus a warning
that the reachability column is the whole point.

AND ONE LINE THAT NEEDS NEITHER ARTIFACT (added 2026-09-07, ORIN-SPECARM).  The
coverage column above asks whether a rule COULD HAVE FIRED on this image.  It
never asked the cheaper question sitting one step in front of it: is the rule
ALLOWED TO FAIL AT ALL?  `PENDING` and `OPTIONAL` rows are scored and printed
and gate nothing, and a spec can therefore be mostly decoration without any
line of output saying so -- which is exactly what jetson-sync1.spec's nine
tick/preempt rows were when a real TICKLESS Jetson capture scored `PASS 17/17`,
exit 0.  So every run now prints a FAILABILITY line under the tally, splitting
the spec's own rules from mbench's default FORBIDs and making the groups add
back up to the total.  It is REPORTING ONLY: no exit code, verdict or gate
depends on it.
"""

import argparse
import os
import re
import sys

# Importing mbench would drop a `scripts/__pycache__/` into the repo, and `.gitignore`
# has no rule for it -- an untracked directory appearing in `git status` every time the
# bench scores a capture is how a real change gets missed in the noise.
sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mbench  # noqa: E402  -- the semantics of record; never re-implemented here

RC_VACUOUS = 4

# Reachability classes, in the order they are reported.
IMG, WIRE, DEAD, FOREIGN, NOANCHOR = "IMG", "WIRE", "DEAD", "FOREIGN", "NO-ANCHOR"

ANCHOR_MIN = 5         # a cover contributing less than this is not evidence
SHORT = 4              # a field value below this is noise, not a `.rodata` string
MAX_BRANCHES = 64      # alternation expansion bound

# A cover must account for MOST of the run, not merely ANCHOR_MIN of it.  An
# absolute floor lets a 33-character run be "covered" by 15 characters of generic
# chunk and field credit borrowed from an unrelated emitter -- which is how
# `[wedge4] preempt-in-section core=` found a home in `:: USB: [usb40]
# readcap-wedge — err={:?} data=[...]`.  Half the run is the threshold.
MIN_COVER_FRAC = 0.5

# A literal run shorter than this is not evidence either way -- `-> ` and `::`
# occur in every image -- so runs below it are dropped before classification.
RUN_MIN = 3

META = set(".^$*+?()[]{}|\\")


def literal_runs(pat):
    """The maximal LITERAL substrings of a regex -- the text the wire must carry
    verbatim.  Character-class contents and `{n,m}` counts are not literal, and
    an escaped metacharacter (`\\[`) is."""
    runs, cur, i, n = [], [], 0, len(pat)
    while i < n:
        c = pat[i]
        if c == "\\" and i + 1 < n:
            nxt = pat[i + 1]
            if nxt in "[]().*+?^$|{}\\/-":       # an escaped literal
                cur.append(nxt)
            # else: a class shorthand (\d, \s, \S ...) -- ends the run
            else:
                runs.append("".join(cur))
                cur = []
            i += 2
            continue
        if c == "[":                              # character class: not literal
            runs.append("".join(cur))
            cur = []
            j = i + 1
            if j < n and pat[j] == "^":
                j += 1
            if j < n and pat[j] == "]":
                j += 1
            while j < n and pat[j] != "]":
                j += 2 if pat[j] == "\\" else 1
            i = j + 1
            continue
        if c == "{":                              # repetition count: not literal
            runs.append("".join(cur))
            cur = []
            j = pat.find("}", i)
            i = (j + 1) if j != -1 else i + 1
            continue
        if c in META:                             # group / alternation / quantifier
            runs.append("".join(cur))
            cur = []
            i += 1
            continue
        cur.append(c)
        i += 1
    runs.append("".join(cur))
    return [r for r in runs if len(r.strip()) >= RUN_MIN]


def rust_string_literals(text):
    """Yield the CONTENTS of every string literal in Rust source, skipping
    comments.  The source is the authority on what text the kernel CAN emit, but
    only its string literals are -- this tree's comments quote wire text
    constantly (`// no [wedge4] preempt-in-section line`), and a rule backed only
    by a comment is backed by nothing."""
    i, n = 0, len(text)
    while i < n:
        c = text[i]
        if c == "/" and i + 1 < n and text[i + 1] == "/":
            j = text.find("\n", i)
            i = n if j == -1 else j + 1
            continue
        if c == "/" and i + 1 < n and text[i + 1] == "*":
            j, depth = i + 2, 1                     # Rust block comments nest
            while j < n and depth:
                if text.startswith("/*", j):
                    depth += 1
                    j += 2
                elif text.startswith("*/", j):
                    depth -= 1
                    j += 2
                else:
                    j += 1
            i = j
            continue
        if c == "r" and i + 1 < n and text[i + 1] in '"#':   # raw string
            j = i + 1
            hashes = 0
            while j < n and text[j] == "#":
                hashes += 1
                j += 1
            if j < n and text[j] == '"':
                close = '"' + "#" * hashes
                k = text.find(close, j + 1)
                if k == -1:
                    break
                yield text[j + 1:k]
                i = k + len(close)
                continue
        if c == '"':
            j, buf = i + 1, []
            while j < n:
                if text[j] == "\\":
                    # keep the escape's payload out of the literal text: a `\n`
                    # in the source is a newline on the wire, never the two
                    # characters a pattern could match.
                    j += 2
                    buf.append("\x00")
                    continue
                if text[j] == '"':
                    break
                buf.append(text[j])
                j += 1
            yield "".join(buf)
            i = j + 1
            continue
        i += 1


def load_source(root):
    """Every string literal in the kernel source, paired with the `.rodata` chunks
    it leaves behind.  The source is the authority on what text this kernel CAN
    print; the image is the authority on which of those sites survived the build."""
    out = []
    for dirpath, _dirs, files in os.walk(root):
        for f in files:
            if not f.endswith(".rs"):
                continue
            p = os.path.join(dirpath, f)
            with open(p, "rb") as fh:
                text = fh.read().decode("utf-8", "replace")
            for lit in rust_string_literals(text):
                chs = chunks_of(lit)
                if chs:
                    out.append((lit, chs))
    return out


_FIELD = re.compile(r"\{[^{}]*\}")


def chunks_of(literal):
    """The literal text a format string leaves in `.rodata`: everything outside
    its `{}` fields.  `\\x00` marks an escape the scanner could not render, and
    is a boundary for the same reason a field is."""
    out = []
    for part in _FIELD.split(literal):
        out.extend(p for p in part.split("\x00") if p)
    return out


def coverable(run, chunks, blob, img):
    """Can the wire produced by this format string contain `run` verbatim?

    The wire is chunk0 + value0 + chunk1 + value1 + ...  `run` is a contiguous
    slice of that, so it must be either wholly inside one chunk, or a suffix of
    one chunk followed by whole chunks (values between them) and ending inside a
    value or at a prefix of the next chunk.

    THE CONDITION THAT MAKES THIS AN ORACLE AND NOT A TAUTOLOGY: the format
    string must contribute at least ANCHOR_MIN characters of its OWN literal
    text to the cover.  Without it every pattern is "coverable" by every format
    string that has a field in it -- a field expands to arbitrary text, so a run
    lying entirely inside one would always match.  That is the check that keeps
    a rule written against a shape the source no longer emits (the pre-fold
    `…live); first key`, where the current format puts `path=…; ` in between)
    from being explained away as ordinary print-time composition."""
    for c in chunks:
        if run in c:
            return True, len(run)

    def value_credit(text):
        """A `{}` field's VALUE is often itself a string literal -- `"FROZEN"`,
        `"caller-pinned"`, `"HEADLESS-COMPOSITOR-REFUSED"` -- so it is `.rodata` too
        and counts toward the cover.  `[orintenant] create … -> {}` contributes only
        the 4-byte chunk `' -> '`; it is the VERDICT WORD after it that makes the
        match specific, and without this credit that rule reads as unemittable.

        THE VALUE MUST BE IN THE IMAGE, not merely in the source.  Crediting a
        source-only value is how `SDMMC: REFUSED to publish` -- whose whole
        emitter is `#[cfg]`-erased from both staged images -- talks its way into
        looking reachable: the words exist in the tree, just not in the build."""
        t = text.strip()
        if len(t) < SHORT or t not in blob:
            return 0
        return len(t) if t.encode("utf-8", "replace") in img else 0

    n = len(chunks)
    for k in range(n):
        ck = chunks[k]
        for a in range(len(ck)):
            head = ck[a:]
            if not head or not run.startswith(head):
                continue
            mass, pos, ci = len(head), len(head), k + 1
            while pos < len(run) and ci < n:
                idx = run.find(chunks[ci], pos)
                if idx == -1:
                    break                       # run ends inside this field
                mass += len(chunks[ci]) + value_credit(run[pos:idx])
                pos = idx + len(chunks[ci])
                ci += 1
            if pos < len(run):                  # trailing field text
                mass += value_credit(run[pos:])
            if mass >= max(ANCHOR_MIN, MIN_COVER_FRAC * len(run)):
                return True, mass
    return False, 0


# A format string's FINGERPRINT is its LONGEST literal chunk, and that is the only
# chunk worth testing against the image.  Its short chunks (` ::`, ` (`, ` -> `,
# ` present=`) are shared with half the tree, so "some chunk of this emitter is in
# the image" is satisfied by coincidence -- which is exactly how the `orinconwin`
# format read as present in an image that does not contain `[orinconwin] win=`.


GRAM = 4


def build_index(literals):
    """gram -> literal indices.  Without it every run is compared against all
    22k source literals and a bench run takes the better part of a minute."""
    idx = {}
    for i, (_lit, chs) in enumerate(literals):
        for c in chs:
            for k in range(len(c) - GRAM + 1):
                idx.setdefault(c[k:k + GRAM], set()).add(i)
    return idx


def emitter_status(run, literals, img, blob, index):
    """(class, detail) for ONE literal run.

    FOREIGN  no format string in the kernel source can put this text on the wire
    DEAD     one can, but none of those format strings is in this image
    WIRE     a format string that can produce it IS in this image"""
    near = set()
    for k in range(len(run) - GRAM + 1):
        near |= index.get(run[k:k + GRAM], frozenset())
    candidates = []
    for i in near:
        lit, chs = literals[i]
        ok, _mass = coverable(run, chs, blob, img)
        if ok:
            candidates.append((lit, chs))
    if not candidates:
        return FOREIGN, (f"no format string in the kernel source can put {run!r} on the wire -- "
                         f"this text is not something this kernel emits (firmware/bootloader "
                         f"output, or a shape the source has moved away from)")
    for lit, chs in candidates:
        fingerprint = max(chs, key=len)
        if fingerprint.encode("utf-8", "replace") in img:
            return WIRE, f"emitter {_short(lit)!r} is in this image"
    best = max(candidates, key=lambda lc: max((len(c) for c in lc[1]), default=0))
    return DEAD, (f"the only site(s) that can emit {run!r} -- e.g. {_short(best[0])!r} -- "
                  f"are NOT in this image: compiled out of this build")


def _short(s, n=58):
    s = s.replace("\x00", "\\")
    return s if len(s) <= n else s[:n] + "…"


def branches(pat, depth=0):
    """Expand `(a|b)` groups into the alternative patterns they stand for.

    An alternation is a DISJUNCTION: `(CAPSTONE COMPLETE|\\[orinbsprun\\] ...)`
    fires if EITHER side can, so flattening it into one literal-run set and
    demanding all of them be present makes a live rule read DEAD.  `orinbsprun`
    is `#[cfg]`-erased from both staged images and `CAPSTONE COMPLETE` is in
    both; that REQUIRE is satisfiable and must not be reported otherwise."""
    i, n = 0, len(pat)
    while i < n:
        c = pat[i]
        if c == "\\":
            i += 2
            continue
        if c == "[":                          # skip a character class wholesale
            j = i + 1
            if j < n and pat[j] == "^":
                j += 1
            if j < n and pat[j] == "]":
                j += 1
            while j < n and pat[j] != "]":
                j += 2 if pat[j] == "\\" else 1
            i = j + 1
            continue
        if c == "(":
            j, level = i + 1, 1               # find this group's matching close
            while j < n and level:
                if pat[j] == "\\":
                    j += 2
                    continue
                if pat[j] == "[":
                    k = j + 1
                    while k < n and pat[k] != "]":
                        k += 2 if pat[k] == "\\" else 1
                    j = k + 1
                    continue
                level += (pat[j] == "(") - (pat[j] == ")")
                j += 1
            inner = pat[i + 1:j - 1]
            if inner.startswith("?"):         # (?:...) (?i) -- not an alternation
                i = j
                continue
            alts, level, start, k = [], 0, 0, 0
            while k < len(inner):             # split inner on TOP-LEVEL `|`
                ch = inner[k]
                if ch == "\\":
                    k += 2
                    continue
                if ch == "[":
                    m = k + 1
                    while m < len(inner) and inner[m] != "]":
                        m += 2 if inner[m] == "\\" else 1
                    k = m + 1
                    continue
                if ch == "(":
                    level += 1
                elif ch == ")":
                    level -= 1
                elif ch == "|" and level == 0:
                    alts.append(inner[start:k])
                    start = k + 1
                k += 1
            alts.append(inner[start:])
            if len(alts) > 1 and depth < 4:
                out = []
                for a in alts:
                    for sub in branches(pat[:i] + a + pat[j:], depth + 1):
                        out.append(sub)
                        if len(out) >= MAX_BRANCHES:
                            return out
                return out
            i = j
            continue
        i += 1
    return [pat]


_ORDER = {IMG: 0, WIRE: 1, DEAD: 2, FOREIGN: 3, NOANCHOR: 4}


def classify(pattern, img, literals, blob, index):
    """(class, detail) for one directive pattern.  The pattern is reachable if
    ANY of its alternation branches is, so branches are scored and the best one
    wins -- flattening `(CAPSTONE COMPLETE|\\[orinbsprun\\] ...)` into one run set
    and demanding all of them makes a live rule read DEAD."""
    best = None
    for b in branches(pattern):
        got = classify_branch(b, img, literals, blob, index)
        if best is None or _ORDER[got[0]] < _ORDER[best[0]]:
            best = got
        if best[0] == IMG:
            break
    return best


def classify_branch(pattern, img, literals, blob, index):
    """A branch is only as reachable as its WEAKEST literal run: the wire must
    carry every one of them, so the run that scores worst decides."""
    runs = literal_runs(pattern)
    if not runs:
        return NOANCHOR, "pattern carries no literal run -- neither artifact can speak to it"

    worst, detail = IMG, ""
    for run in runs:
        if run.encode("utf-8", "replace") in img:
            cls, why = IMG, ""
        else:
            cls, why = emitter_status(run, literals, img, blob, index)
            if cls == WIRE:
                why = (f"{run!r} is not contiguous in the image -- composed at print time, "
                       f"so only the wire can carry it and `strings` cannot confirm it; " + why)
        if _ORDER[cls] > _ORDER[worst]:
            worst, detail = cls, why
    return worst, detail


def find_kernel(path):
    if os.path.isdir(path):
        cand = os.path.join(path, "kernel.elf")
        if os.path.exists(cand):
            return cand
        raise SystemExit(f"orin-specscore: no kernel.elf under {path}")
    return path


# =====================================================================================
# --self-test (TOOLING1, 2026-10-13; ARCH-CONFORMANCE 14, rmbp-ledger B107). Until this, NOTHING
# ran this tool: `grep -c orin-specscore unaos/arroyo` was 0, and B107 recorded adding `--explain`
# to it "with no regression protection at all: if --explain breaks tomorrow, nothing notices".
# This is what a gate runs, headless, in about a second, touching no hardware and no bench file:
#   (1) THE CORPUS LOOP B107 named as the test -- `--explain` over EVERY scripts/specs/*.spec, each
#       rc 0 with a directive count; a spec that stops parsing reds here by name.
#   (2) the six `--explain` REFUSALS (a capture or any capture-side flag beside --explain is rc 2);
#   (3) scoring with no --image: a canned PASS is rc 0 and says the coverage question was not asked,
#       a canned missing REQUIRE is rc 1 (mbench's verdict, passed through unchanged);
#   (4) THE COVERAGE COLUMN, the reason the tool exists, on a synthetic source tree + "image": one
#       rule of each class IMG / WIRE / DEAD / FOREIGN classifies as such, a clean pass carrying a
#       DEAD FORBID is RC_VACUOUS (4), and --no-coverage-gate / --accept-dead each restore rc 0;
#   (5) the checked-in real pair specs/jetson-sync1.spec + jetson-sync1-green.capture scores PASS.
# Fixtures live in a TemporaryDirectory, so the caller pins TMPDIR (LAWS: never /tmp on this bench;
# `arroyo gates` points it into unaos/target/).
# =====================================================================================
_ST_SRC = r"""
fn alpha() { serial_println!(":: DEMO: alpha ready ::"); }
fn beta(x: bool) { serial_println!("[demo] live={} mode=ok", if x { "LIVE" } else { "FROZEN" }); }
fn ghost() { serial_println!("[ghost] compiled out entirely ::"); }
"""
# The "image": alpha's whole literal, beta's two chunks and both of its values -- and NOT ghost.
_ST_IMG = b"\x7fELF\x00:: DEMO: alpha ready ::\x00[demo] live=\x00 mode=ok\x00LIVE\x00FROZEN\x00"
_ST_SPEC = """\
# orin-specscore self-test spec
REQUIRE :: DEMO: alpha ready ::
REQUIRE \\[demo\\] live=FROZEN mode=ok
FORBID \\[ghost\\] compiled out
OPTIONAL NVIDIA firmware says hello
"""
_ST_CAP_PASS = b":: DEMO: alpha ready ::\r\n[demo] live=FROZEN mode=ok\r\n"
_ST_CAP_FAIL = b":: DEMO: alpha ready ::\r\n"


def run_self_test():
    import contextlib
    import glob
    import io
    import tempfile
    results = []

    def check(name, cond, detail=""):
        results.append((name, bool(cond), detail))

    def call(argv):
        """main(argv) in-process, output captured; argparse's exit becomes an rc."""
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            try:
                rc = main(argv)
            except SystemExit as e:
                rc = e.code if isinstance(e.code, int) else 2
        return rc, out.getvalue() + err.getvalue()

    here = os.path.dirname(os.path.abspath(__file__))
    specs = sorted(glob.glob(os.path.join(here, "specs", "*.spec")))
    check("corpus: specs/*.spec found", len(specs) > 0, f"{len(specs)} spec(s)")
    for sp in specs:
        rc, out = call(["--explain", "--spec", sp])
        check(f"explain {os.path.basename(sp)}", rc == 0 and "effective directive(s)" in out,
              f"rc={rc}" + ("" if rc == 0 else " " + out.strip().splitlines()[-1][:120] if out.strip() else ""))

    with tempfile.TemporaryDirectory(prefix="specscore-selftest-") as td:
        src = os.path.join(td, "src")
        os.makedirs(src)
        with open(os.path.join(src, "demo.rs"), "w") as f:
            f.write(_ST_SRC)
        img = os.path.join(td, "kernel.elf")
        spec = os.path.join(td, "selftest.spec")
        cap_pass = os.path.join(td, "pass.log")
        cap_fail = os.path.join(td, "fail.log")
        for path, data in ((img, _ST_IMG), (spec, _ST_SPEC.encode()),
                           (cap_pass, _ST_CAP_PASS), (cap_fail, _ST_CAP_FAIL)):
            with open(path, "wb") as f:
                f.write(data)

        # (2) the refusals -- every capture-side input beside --explain is rc 2, never a silent no-op
        for label, extra in (("a capture", [cap_pass]), ("--image", ["--image", img]),
                             ("--source", ["--source", src]), ("--accept-dead", ["--accept-dead", "x"]),
                             ("--no-coverage-gate", ["--no-coverage-gate"]),
                             ("--quiet-optional", ["--quiet-optional"])):
            rc, out = call(["--explain", "--spec", spec] + extra)
            check(f"explain refuses {label}", rc == 2 and "--explain takes no capture" in out, f"rc={rc}")

        # (3) no --image: mbench's verdict, unchanged, and the warning that coverage was not asked
        rc, out = call([cap_pass, "--spec", spec])
        check("no-image PASS is rc 0 and says coverage unasked",
              rc == mbench.RC_PASS and "no --image" in out, f"rc={rc}")
        rc, out = call([cap_fail, "--spec", spec])
        check("no-image missing REQUIRE is rc 1", rc == mbench.RC_FAIL, f"rc={rc}")

        # (4) the coverage column: one rule per class, then the exit code it moves
        with open(img, "rb") as f:
            imgb = f.read()
        literals = load_source(src)
        blob = "\x00".join(lit for lit, _ in literals)
        index = build_index(literals)
        for pat, want in ((r":: DEMO: alpha ready ::", IMG),
                          (r"\[demo\] live=FROZEN mode=ok", WIRE),
                          (r"\[ghost\] compiled out", DEAD),
                          (r"NVIDIA firmware says hello", FOREIGN)):
            got = classify(pat, imgb, literals, blob, index)[0]
            check(f"classify {want:<7} {pat}", got == want, f"got={got}")
        rc, out = call([cap_pass, "--spec", spec, "--image", img, "--source", src])
        check("clean pass with a DEAD FORBID is PASS-BUT-VACUOUS (4)",
              rc == RC_VACUOUS and "PASS-BUT-VACUOUS" in out, f"rc={rc}")
        rc, out = call([cap_pass, "--spec", spec, "--image", img, "--source", src, "--no-coverage-gate"])
        check("--no-coverage-gate restores rc 0", rc == mbench.RC_PASS, f"rc={rc}")
        rc, out = call([cap_pass, "--spec", spec, "--image", img, "--source", src, "--accept-dead", "ghost"])
        check("--accept-dead <substring> restores rc 0", rc == mbench.RC_PASS, f"rc={rc}")
        rc, out = call([cap_fail, "--spec", spec, "--image", img, "--source", src])
        check("a FAIL stays FAIL with --image (never turned into a pass)", rc == mbench.RC_FAIL, f"rc={rc}")

    # (5) the real checked-in pair
    rspec = os.path.join(here, "specs", "jetson-sync1.spec")
    rcap = os.path.join(here, "specs", "jetson-sync1-green.capture")
    if os.path.exists(rspec) and os.path.exists(rcap):
        rc, out = call([rcap, "--spec", rspec])
        check("real pair jetson-sync1 green capture scores PASS", rc == mbench.RC_PASS, f"rc={rc}")
    else:
        check("real pair jetson-sync1 present", False, "specs/jetson-sync1{.spec,-green.capture} missing")

    bad = [r for r in results if not r[1]]
    for name, ok, detail in results:
        if not ok or os.environ.get("SPECSCORE_SELFTEST_VERBOSE"):
            print(f"  {'✅' if ok else '❌'} {name}" + (f"  ({detail})" if detail else ""))
    n_explain = sum(1 for r in results if r[0].startswith("explain ") and "refuses" not in r[0])
    print(f"  (corpus: --explain over {n_explain} spec(s); set SPECSCORE_SELFTEST_VERBOSE=1 to list every check)")
    if bad:
        print(f"  ❌ SPECSCORE SELF-TEST FAIL — {len(bad)}/{len(results)} check(s) failed")
        return 1
    print(f"  ✅ SPECSCORE SELF-TEST PASS — {len(results)}/{len(results)}")
    return 0


def main(argv=None):
    ap = argparse.ArgumentParser(
        description="score a jetson capture and report, per rule, whether it could have fired")
    # --explain (rmbp 17, rmbp-ledger B103): `capture` is OPTIONAL so the spec can be asked what
    # it enforces WITHOUT a log. The gap this closes cost two seats an hour: a `[pstrip]`-style
    # question -- "is there a FORBID for this?" -- was answered by grepping the .spec files, which
    # returned a confident ZERO because `mbench.parse_spec` APPENDS `DEFAULT_FORBIDS` to every
    # spec at parse time. The information existed only at RUNTIME (`Directive.label()` marks a
    # builtin with `*`), so reading the spec file was the only thing either seat COULD do without
    # a capture, and reading the spec file cannot see it. See the --explain block in main().
    ap.add_argument("capture", nargs="?", default=None,
                    help="the serial capture to score (a finished log); omit it with --explain")
    ap.add_argument("--spec", help="the witness spec (required unless --self-test)")
    ap.add_argument("--image", help="staged flash dir, or the kernel.elf the capture came from")
    ap.add_argument("--source", default=None,
                    help="kernel source root the image was built from "
                         "(default: crates/kernel/src beside this script's repo)")
    ap.add_argument("--no-coverage-gate", action="store_true",
                    help="report vacuity but keep mbench's exit code")
    ap.add_argument("--accept-dead", default="",
                    help="comma-separated list of rules whose unfireability is known and "
                         "accepted for this image (e.g. one that keys on FIRMWARE output, which "
                         "is not in kernel.elf by construction). Each item is either a SPEC LINE "
                         "NUMBER or a SUBSTRING OF THE PATTERN; prefer the substring for anything "
                         "written down, because line numbers move whenever the spec gains a "
                         "comment. Accepted rules are still listed, they just do not trip the "
                         "coverage gate. Deliberately a HARNESS argument and NOT spec syntax -- "
                         "the exemption is the operator's, per image, and reviewable in the "
                         "command line rather than buried in the spec.")
    ap.add_argument("--quiet-optional", action="store_true",
                    help="omit OPTIONAL/PENDING rows that neither hit nor are DEAD")
    ap.add_argument("--explain", action="store_true",
                    help="print the EFFECTIVE directive list for --spec (builtins included, "
                         "marked) and exit. No capture, no image, no scoring: it answers "
                         "'what does this spec actually enforce' before a boot exists.")
    ap.add_argument("--self-test", action="store_true",
                    help="no capture, no image, no hardware: prove this tool on canned fixtures and "
                         "the whole checked-in spec corpus, then exit 0/1 (what `arroyo gates` runs)")
    args = ap.parse_args(argv)

    if args.self_test:
        _other = [n for n, v in (("a capture", args.capture), ("--spec", args.spec),
                                 ("--image", args.image), ("--source", args.source),
                                 ("--accept-dead", args.accept_dead), ("--explain", args.explain),
                                 ("--no-coverage-gate", args.no_coverage_gate),
                                 ("--quiet-optional", args.quiet_optional)) if v]
        if _other:
            ap.error("--self-test takes no other argument; got " + ", ".join(_other))
        return run_self_test()
    if not args.spec:
        ap.error("the following arguments are required: --spec")

    if not args.explain and args.capture is None:
        ap.error("a capture is required unless --explain is given")

    # REFUSE LOUDLY (orin 23's ruling on this change): a capture-side flag passed beside
    # `--explain` is IGNORED by construction, because the block below returns before any of them
    # is read -- and "a flag that does nothing is a lie" in a tool whose whole reason to exist is
    # that a rule which CANNOT FIRE looks identical to one that passed. Refusing costs three
    # lines and removes a silent no-op from the one place a reader comes to stop being fooled.
    #
    # orin named `--image` and `--accept-dead`; the set below is all FIVE capture-side flags,
    # because the principle does not distinguish them and refusing two of five would leave three
    # lies standing. Named here rather than assumed silently: narrow it if that is not wanted.
    if args.explain:
        # The CAPTURE itself is on this list and it is the biggest instance: passing one beside
        # `--explain` was silently ignored, and it is the likeliest slip of all (typing the log
        # out of habit). orin named the two flags; this is the same lie wearing a positional.
        _cap_side = [n for n, v in (("a capture", args.capture),
                                    ("--image", args.image), ("--source", args.source),
                                    ("--accept-dead", args.accept_dead),
                                    ("--no-coverage-gate", args.no_coverage_gate),
                                    ("--quiet-optional", args.quiet_optional)) if v]
        if _cap_side:
            ap.error("--explain takes no capture or capture-side flags; got " + ", ".join(_cap_side))

    # ---- --explain: the effective directive list, and nothing else -------------------------
    #
    # READ-ONLY BY CONSTRUCTION and it lands HERE rather than in `mbench.py` on purpose: mbench
    # IS the gate, its modes are the semantics of record, and this file already imports it and
    # holds the parsed objects six lines before it opens a capture. Enlarging the gate to answer
    # a question a consumer already holds would be the drift the header refuses.
    #
    # A FLAT LIST, deliberately. The failure was not knowing a directive EXISTED; ranking or
    # explaining would invent a problem and collide with this tool's real one (could it fire).
    # The one field that is load-bearing past the list is the BUILTIN MARK, because that is
    # exactly the information a reader of the .spec file cannot see.
    if args.explain:
        try:
            directives = mbench.parse_spec(args.spec)
        except mbench.SpecError as e:
            print(f"orin-specscore: spec error: {e}", file=sys.stderr)
            return mbench.RC_ERROR
        n_builtin = sum(1 for d in directives if d.builtin)
        print(f"── orin-specscore --explain ── {os.path.basename(args.spec)}")
        print(f"   {len(directives)} effective directive(s): "
              f"{len(directives) - n_builtin} from the spec, {n_builtin} builtin "
              f"(marked *, appended by mbench.parse_spec to EVERY spec)")
        print()
        for d in directives:
            where = f"{os.path.basename(args.spec)}:{d.spec_line}" if not d.builtin else "mbench DEFAULT_FORBIDS"
            # DELIMITED, not bare (pi 9, review of this change): `parse_spec` `.strip()`s the line
            # (`mbench.py:256`), so a stored pattern cannot CARRY a trailing space -- which makes the
            # reader who matters the one who WROTE `FORBID span_blocks=2048 ` and is asking why their
            # bound does not bind. Bare, the space's ABSENCE reads past easily; delimited, it is
            # unmistakable. That inversion is a real incident: a trailing space the parser deletes,
            # turning a bound key into an unbounded one, and this tool is where it gets diagnosed.
            #
            # WHICH DELIMITER, measured over the corpus rather than chosen by taste -- 692
            # spec-authored directives across 11 specs contain: single-quote 7, double-quote 3,
            # BACKTICK 0. The first cut of this used single quotes and rendered
            # `:: SCHED: task 'el0-midden' -> core` with four identical quote characters, which is
            # precisely the ambiguity the delimiter was added to remove (pi 9 again, on a pattern in
            # their own file that this tool's acceptance spec does not contain).
            #
            # AND THE CHOICE IS ASSERTED, NOT ASSUMED. "Zero collisions today" is a fact about
            # today's corpus, and a delimiter nothing contains is a delimiter nothing TESTS. So a
            # pattern carrying the delimiter is NAMED on its own row instead of rendering ambiguous
            # output: the day a spec gains a backtick, this says so rather than quietly lying.
            # `repr()` is NOT used for any of it -- it doubles the backslashes every regex here is
            # made of, so the tool would misreport the pattern it exists to clarify.
            DELIM = "`"
            clash = " ⚠ pattern contains the delimiter — this row's quoting is ambiguous" if DELIM in d.pattern else ""
            print(f"   {d.label():<12} {where:<28} {DELIM}{d.pattern}{DELIM}{clash}")
        print()
        print("   * = builtin: NOT in the spec file, enforced anyway. A grep over the spec "
              "cannot see these.")
        return mbench.RC_PASS

    try:
        directives = mbench.parse_spec(args.spec)
    except mbench.SpecError as e:
        print(f"orin-specscore: spec error: {e}", file=sys.stderr)
        return mbench.RC_ERROR

    matcher = mbench.Matcher(directives)
    with open(args.capture, "rb") as f:
        data = f.read()
    for raw in data.splitlines():
        matcher.feed_raw(raw)
    matcher.unterminated = bool(data) and not data.endswith(b"\n")
    verdict, rc = matcher.run_verdict()

    img = literals = blob = index = None
    if args.image:
        kelf = find_kernel(args.image)
        with open(kelf, "rb") as f:
            img = f.read()
        root = args.source or os.path.join(
            os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
            "crates", "kernel", "src")
        if not os.path.isdir(root):
            raise SystemExit(f"orin-specscore: no kernel source at {root} (pass --source)")
        literals = load_source(root)
        blob = "\x00".join(lit for lit, _ in literals)
        index = build_index(literals)

    reach = {}
    if img is not None:
        for d in directives:
            if d.builtin:
                continue
            reach[id(d)] = classify(d.pattern, img, literals, blob, index)

    kinds = sorted(directives, key=lambda d: (mbench.KIND_ORDER[d.kind], d.spec_line))
    print(f"── orin-specscore ── {os.path.basename(args.capture)}"
          f"  vs  {os.path.basename(args.spec)}")
    if img is not None:
        print(f"   image: {kelf}")
    else:
        print("   image: (none given) -- reachability UNKNOWN; every '0 hits' row below "
              "may be a rule that cannot fire")
    print()

    # Accept a spec LINE NUMBER or a SUBSTRING OF THE PATTERN.  Line numbers are what
    # the report prints and are the obvious thing to copy, but they move the moment
    # anyone adds a comment to the spec -- and this file is mostly comment.  A recorded
    # exemption set keyed on line numbers silently stops matching after an edit and the
    # gate goes quiet, which is the same failure this whole tool exists to prevent, so
    # anything written down for reuse should be keyed on the pattern.
    accept_lines, accept_subs = set(), []
    for tok in args.accept_dead.split(","):
        tok = tok.strip()
        if not tok:
            continue
        bare = tok[1:] if tok[:1] == "L" and tok[1:].isdigit() else tok
        if bare.isdigit():
            accept_lines.add(int(bare))
        else:
            accept_subs.append(tok)

    def is_accepted(d):
        return d.spec_line in accept_lines or any(s in d.pattern for s in accept_subs)

    vacuous_failable, vacuous_other, vacuous_accepted = [], [], []
    for d in kinds:
        cls, detail = reach.get(id(d), (None, ""))
        failable = d.kind in ("REQUIRE", "COUNT", "FORBID")
        if (args.quiet_optional and not failable and not d.hits
                and cls != DEAD and d.kind != "COMPLETE"):
            continue
        tag = "" if cls is None else f"[{cls:^9}]"
        print(f"  {d.glyph()} {d.label():<11} {tag} {d.pattern}")
        print(f"       {d.note()}")
        if cls in (WIRE, DEAD, FOREIGN) and detail:
            print(f"       reach: {detail}")
        if cls in (DEAD, FOREIGN) and not d.hits:
            if is_accepted(d):
                vacuous_accepted.append(d)
            else:
                (vacuous_failable if failable else vacuous_other).append(d)

    req = [d for d in directives if d.kind in ("REQUIRE", "COUNT")]
    got = sum(1 for d in req if d.satisfied())
    forb = sum(d.hits for d in directives if d.kind == "FORBID")
    print("  ─────")
    print(f"  {verdict} — {got}/{len(req)} required witnesses, {forb} forbidden hit(s), "
          f"{matcher.lineno} lines scanned")

    # THE SECOND WAY A ROW CAN BE COVERAGE-CLAIMED-AND-NOT-HELD, and until 2026-09-07 this
    # tool printed only the first.  The COVERAGE block below asks "could this rule have
    # FIRED on this image".  It never asked the cheaper question one line above it: is this
    # rule ALLOWED TO FAIL AT ALL?  A PENDING or OPTIONAL row is scored, printed with a
    # glyph, and counted in nothing -- `failable` (below) is what decides, and neither kind
    # is in it.  ORIN-SPECARM found the cost: jetson-sync1.spec's NINE tick/preempt rows
    # were all PENDING/OPTIONAL, so a Jetson image that booted silently TICKLESS scored
    # `PASS -- 17/17 required witnesses, 0 forbidden hit(s)`, exit 0 -- measured on a real
    # pre-flip capture.  The flight could not fail on the thing the flight was for, and no
    # line of this tool's output said so.  It is a property of the SPEC, not of the image,
    # so it prints unconditionally: without `--image` the coverage block never runs, and
    # that is exactly when the hole is least visible.
    # ⚠ REPORTING ONLY.  Nothing here touches `rc`, `verdict`, `satisfied()` or the
    # vacuity gate; a spec of a hundred OPTIONALs still exits 0 if mbench says PASS.
    # Deciding WHICH of these should be failable is a judgement about the subsystem and
    # belongs in the spec, per rule, with a go-red proof -- this only refuses to let the
    # question go unasked.
    # The arithmetic is made to CLOSE against the directive total, deliberately: a reader who
    # cannot add the groups back up to the whole has been handed a number they must take on
    # trust, which is the habit this line exists to break.  `COMPLETE` is its own group
    # because it is neither -- it never fails, but it does move the code (it is what
    # separates TRUNCATED from FAIL on a cut capture; mbench's rule 3).  And mbench's DEFAULT
    # FORBIDs are counted apart from the spec's own: they are failable and they are real
    # coverage, but they are not something the spec's author wrote or can be credited with,
    # and folding them in is how a "spec-declared FORBIDs" tally goes quietly wrong (measured
    # 2026-09-07: jetson-sync1's header said 15, a naive parse said 19, the file had 16).
    decl = [d for d in directives if not d.builtin]
    n_pend = sum(1 for d in decl if d.kind == "PENDING")
    n_opt = sum(1 for d in decl if d.kind == "OPTIONAL")
    n_comp = sum(1 for d in decl if d.kind == "COMPLETE")
    n_failable = sum(1 for d in decl if d.kind in ("REQUIRE", "COUNT", "FORBID"))
    n_builtin = len(directives) - len(decl)
    comp = f", {n_comp} COMPLETE marker(s) gating TRUNCATED-vs-FAIL" if n_comp else ""
    extra = f" (+{n_builtin} of mbench's default FORBIDs, also failable)" if n_builtin else ""
    print(f"  ◦ FAILABILITY: {n_failable} of the {len(decl)} rule(s) THIS SPEC DECLARES can fail it "
          f"(REQUIRE/COUNT/FORBID){extra};")
    print(f"    {n_pend + n_opt} CANNOT ({n_pend} PENDING + {n_opt} OPTIONAL){comp}. "
          "A ⏳/◦ row is a reading, never a pass.")

    if img is None:
        print("  ⚠ no --image: the coverage question was not asked, let alone answered.")
        return rc

    print()
    print("  ── COVERAGE ─────────────────────────────────────────────────────────")
    if vacuous_failable:
        print(f"  ❌ {len(vacuous_failable)} FAILABLE rule(s) could NOT have fired on this image."
              "  Their clean rows are")
        print("     vacuous: they scored nothing because nothing could score them.")
        for d in vacuous_failable:
            print(f"       {d.kind:<8} L{d.spec_line:<5} {d.pattern}")
    else:
        print("  ✅ every failable rule (REQUIRE/FORBID) is reachable on this image.")
    if vacuous_accepted:
        print(f"  ◦  {len(vacuous_accepted)} unfireable rule(s) accepted for this image by "
              "--accept-dead (not gated):")
        for d in vacuous_accepted:
            print(f"       {d.kind:<8} L{d.spec_line:<5} {d.pattern}")
    if vacuous_other:
        print(f"  ◦  {len(vacuous_other)} OPTIONAL/PENDING rule(s) also cannot fire on this image "
              "(they cannot fail,")
        print("     but a ⏳ on one of them can never be promoted from this image):")
        for d in vacuous_other:
            print(f"       {d.kind:<8} L{d.spec_line:<5} {d.pattern}")
    n_split = sum(1 for d in directives if reach.get(id(d), (None,))[0] == WIRE)
    if n_split:
        print(f"  ⚠  {n_split} rule(s) scored WIRE: the emitter is in the image, but the matched")
        print("     text is composed at print time, so `strings` cannot confirm it and only the")
        print("     wire can. The anchor proves the instrument is compiled in; it does not prove")
        print("     the format string joins the pieces in the order the pattern wants.")

    if vacuous_failable and rc == mbench.RC_PASS and not args.no_coverage_gate:
        print()
        print("  ❌ PASS-BUT-VACUOUS: the capture passed, but the pass does not carry the")
        print("     coverage the table appears to claim.  (--no-coverage-gate to override.)")
        return RC_VACUOUS
    return rc


if __name__ == "__main__":
    sys.exit(main())
