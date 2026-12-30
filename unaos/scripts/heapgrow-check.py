#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""GATE-HEAPGROW (LEDGER SR10725): the big aarch64 heap never rides a card.

UNAOS_HEAPGROW=1 (kernel feature `heapgrow`) lets the Pi heap pass 48 MiB. Until the bench boot of the heapprobe image has
been read (pi-queue HEAPMETAL), only `./arroyo kernel8-test` and `kernel8-run` may arm it. This gate reads every image
recipe and env file and is RED on any line that names the knob or the feature where a card could come from.

  * unaos/scripts, unaos/builder, unaos/fixtures, unaos/crates/bootloader, tools: no file names it. Excepted: this file,
    and the one row of banner-cert.sh's table.
  * crates/kernel/Cargo.toml: the feature's own definition only; no other feature and no default pulls it in.
  * arroyo: code lines name it only at the known places below. Anything else is RED, so a new place is a decision.

usage: heapgrow-check.py [<repo root>]    exit 0 green, 1 red, 2 no verdict (a control failed).
"""
import os
import re
import sys

ROOT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
NAME = re.compile(r"heapgrow", re.I)
DIRS = ["unaos/scripts", "unaos/builder", "unaos/fixtures", "unaos/crates/bootloader", "tools"]
SELF = "unaos/scripts/heapgrow-check.py"
red, seen = [], {}


def lines(rel):
    with open(os.path.join(ROOT, rel), encoding="utf-8", errors="replace") as f:
        return f.read().split("\n")


def bad(rel, n, why, text):
    red.append(f"RED {rel}:{n} {why}: {text.strip()[:140]}")


# 1. Image recipes and env files.
files = 0
for d in DIRS:
    for base, sub, names in os.walk(os.path.join(ROOT, d)):
        sub[:] = [x for x in sub if x not in ("target", ".git", "__pycache__", "specs")]
        for name in names:
            path = os.path.join(base, name)
            rel = os.path.relpath(path, ROOT)
            if rel == SELF or os.path.islink(path) or os.path.getsize(path) > 4 << 20:
                continue
            files += 1
            for n, l in enumerate(lines(rel), 1):
                if not NAME.search(l):
                    continue
                if rel == "unaos/scripts/banner-cert.sh" and l.startswith("heapgrow|"):
                    seen["banner-cert"] = seen.get("banner-cert", 0) + 1
                    continue
                bad(rel, n, "a metal image recipe or env file names the knob", l)

# 2. The kernel's Cargo.toml.
for n, l in enumerate(lines("unaos/crates/kernel/Cargo.toml"), 1):
    code = l.split("#", 1)[0]
    if NAME.search(code):
        if re.fullmatch(r'heapgrow = \["baremetal"\]\s*', code):
            seen["cargo"] = seen.get("cargo", 0) + 1
        else:
            bad("unaos/crates/kernel/Cargo.toml", n, "a feature pulls heapgrow in", l)

# 3. arroyo, by place: the enclosing function, or the arm of the verb switch at the file's end.
where = ""
for n, l in enumerate(lines("unaos/arroyo"), 1):
    m = re.match(r"([A-Za-z_0-9]+)\(\) *\{", l)
    if m:
        where = m.group(1)
    elif l.startswith(("}", "esac", "fi")):
        where = ""
    m = re.match(r"    ([a-z0-9_|\"*-]+)\)( |$)", l)
    if m and not where:
        where = "arm:" + m.group(1)
    elif where.startswith("arm:") and re.match(r"        ;;", l):
        where = ""
    code = "" if l.lstrip().startswith("#") else l.split("   # ", 1)[0]
    if not NAME.search(code):
        continue
    key = None
    if where in ("arm:kernel8-run|run-pi", "arm:kernel8-test|test-pi") and code.strip() == 'export UNAOS_HEAPGROW="${UNAOS_HEAPGROW-1}"':
        key = where
    elif where == "kernel8" and (
        code.strip() in ('if [ -n "${UNAOS_HEAPGROW:-}" ]; then', 'K8_FEATS="${K8_FEATS},heapgrow"')
        or code.strip().startswith("echo ")
    ):
        key = "kernel8-arm"
    elif not where and code.strip() == 'if [ -n "${UNAOS_HEAPGROW:-}" ]; then':
        key = "refusal"
    elif code.strip().startswith('echo "✖ UNAOS_HEAPGROW'):
        key = "refusal"
    elif code.startswith('  "arm-pi '):
        key = "check-leg"
    elif code.startswith("GATES_SET=") or where in ("_gates_one", "_gates_plant"):
        key = "gate-wiring"
    if key is None:
        bad("unaos/arroyo", n, f"the knob outside its places (in {where or 'the top level'})", l)
    else:
        seen[key] = seen.get(key, 0) + 1

# Controls: the places it must be found at. If one is gone the reader is broken or the refusal is.
text = "\n".join(lines("unaos/arroyo"))
i = text.find('\nif [ -n "${UNAOS_HEAPGROW:-}" ]; then')
block = text[i:text.find("\nfi\n", i)] if i >= 0 else ""
missing = [k for k in ("banner-cert", "cargo", "arm:kernel8-run|run-pi", "arm:kernel8-test|test-pi", "kernel8-arm", "refusal") if not seen.get(k)]
if "kernel8|baremetal|" not in block or "kernel8-install|install-pi|" not in block or "exit 1" not in block:
    missing.append("the refusal on the card verbs")
for r in red:
    print(r)
print(f"GATE-HEAPGROW: files={files} places={sum(seen.values())} red={len(red)} -> {'FAIL' if red else 'NO VERDICT' if missing or files < 50 else 'PASS'}"
      + (f" (not found: {', '.join(missing)})" if missing else ""))
sys.exit(1 if red else 2 if missing or files < 50 else 0)
