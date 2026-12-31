#!/usr/bin/env python3
# SPDX-License-Identifier: LGPL-3.0-or-later
"""Read the encoding tables of src/font/encoding.rs and font_core's STANDARD_ENCODING against the fontTools installed
(PYTHONPATH) and CPython's cp1252. The generator that wrote them is not in the tree; this is what holds them to a version.

  PYTHONPATH=<fontTools 4.69.1> python3 oracle/check_encodings.py"""
import re, sys
from pathlib import Path

from fontTools import agl, version
from fontTools.cffLib import cffStandardStrings
from fontTools.encodings import MacRoman, StandardEncoding

HERE = Path(__file__).resolve().parent
enc = (HERE / "../src/font/encoding.rs").read_text()
t1 = (HERE / "../../../text/font_core/src/type1.rs").read_text()
strs = (HERE / "../../../text/font_core/src/cff_strings.rs").read_text()


def body(src, name):
    return re.search(rf"static {name}: [^=]*= \[(.*?)\n\s*\];", src, re.S).group(1)


def names(src, name):
    return re.findall(r'"([^"]*)"', body(src, name))


def undef(t):
    return ["" if n == ".notdef" else n for n in t]


bad = []


def same(what, ours, theirs):
    diff = [(i, a, b) for i, (a, b) in enumerate(zip(ours, theirs)) if a != b]
    if diff or len(ours) != len(theirs):
        bad.append(what)
        print(f"{what}: {len(ours)} and {len(theirs)} entries, {len(diff)} differ: {diff[:8]}")


strings = names(strs, "STANDARD_STRINGS")
same("STANDARD_STRINGS", strings, cffStandardStrings)
sids = [int(n) for n in re.findall(r"\d+", body(t1, "STANDARD_ENCODING"))]
same("STANDARD_ENCODING", ["" if s == 0 else strings[s] for s in sids], undef(StandardEncoding.StandardEncoding))
mac = ["" if c < 32 or c == 127 else n for c, n in enumerate(undef(MacRoman.MacRoman))]   # control codes are undefined here
mac[202], mac[240] = "space", ""                              # ISO 32000-1 Annex D
same("MAC_ROMAN", names(enc, "MAC_ROMAN"), mac)
full = {n: u[0] if isinstance(u, (list, tuple)) else u for n, u in agl.LEGACY_AGL2UV.items()}      # AGL 2.0; AGL2UV is AGLFN 1.7
by_code = {**{u: n for n, u in full.items() if n.endswith("superior")}, **agl.UV2AGL}
win = []
for c in range(256):
    try:
        u = ord(bytes([c]).decode("cp1252"))
    except UnicodeDecodeError:
        u = None
    n = by_code.get(u, "") if c >= 32 else ""
    win.append({127: "bullet", 160: "space", 173: "hyphen"}.get(c, n or ("bullet" if c > 32 else "")))
same("WIN_ANSI", names(enc, "WIN_ANSI"), win)
ours = {n: int(v, 16) for n, v in re.findall(r'\("([^"]+)", 0x([0-9A-F]+)\)', body(enc, "AGL"))}
used = {n for t in (StandardEncoding.StandardEncoding, mac, win) for n in t if n in full and n not in agl.AGL2UV}
theirs = {**agl.AGL2UV, **{n: full[n] for n in used}}
same("AGL", sorted(ours.items()), sorted(theirs.items()))
print(f"fontTools {version}: 5 tables read, {len(bad)} not the same")
sys.exit(bool(bad))
