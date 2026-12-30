#!/usr/bin/env python3
"""URLCORE (SR87): generate src/url/idna_tables.rs — the Unicode data UTS #46 processing needs.

Usage:
    python3 -I tools/gen_idna.py <dir> > src/url/idna_tables.rs

<dir> holds the four Unicode files named in PINS, from https://www.unicode.org/Public/18.0.0/ (sha256 checked):
  * idna/IdnaMappingTable.txt: the UTS #46 mapping table;
  * ucd/extracted/DerivedJoiningType.txt: Joining_Type, for the CheckJoiners ContextJ rule;
  * ucd/UnicodeData.txt and ucd/DerivedNormalizationProps.txt: the properties NFC and the validity criteria read
    (Canonical_Combining_Class, canonical Decomposition_Mapping, Full_Composition_Exclusion, Bidi_Class,
    General_Category=Mark).

The output is DATA ONLY. UseSTD3ASCIIRules is false in every WHATWG URL call ("domain to ASCII" with
beStrict = false; the strict path's STD3 check is an ASCII rule applied in code), so the pre-16.0
disallowed_STD3_valid / disallowed_STD3_mapped statuses fold to valid / mapped here, which is what 16.0's
table already says.
"""
import hashlib, os, sys

UNICODE = "18.0.0"
PINS = {
    "DerivedJoiningType.txt": "e2408ff2c92b175b0f7bf62c989bbb54c7b077528fe31f8d69b96fa09e7d61ed",
    "DerivedNormalizationProps.txt": "98ac7f67d985fe781e317f6182e885e94cabb0c314769e6dd73e48b226931ccd",
    "IdnaMappingTable.txt": "a03b1eb38032268c696406a83f0972d6a815acd2c8d4151d42ec0fda70ffced1",
    "UnicodeData.txt": "0736451de439ae7baf1425136617da495e09ee5afbe6e394374db7009ea08950",
}


def read(name):
    raw = open(os.path.join(sys.argv[1], name), "rb").read()
    h = hashlib.sha256(raw).hexdigest()
    if h != PINS[name]:
        sys.exit("gen_idna: %s sha256 %s != pinned %s" % (name, h, PINS[name]))
    return raw.decode("utf-8")


def fields(name):
    for line in read(name).splitlines():
        line = line.split("#", 1)[0].strip()
        if line:
            yield [x.strip() for x in line.split(";")]


def span(s):
    lo, _, hi = s.partition("..")
    return range(int(lo, 16), int(hi or lo, 16) + 1)


if len(sys.argv) != 2:
    sys.exit(__doc__)

VALID, IGNORED, MAPPED, DEVIATION, DISALLOWED = 0, 1, 2, 3, 4
MAXCP = 0x110000

# ---------------------------------------------------------------- the mapping table, as [(start, status, mapping)]
rows = []
status_of = {"valid": VALID, "ignored": IGNORED, "mapped": MAPPED, "deviation": DEVIATION, "disallowed": DISALLOWED}
for f in fields("IdnaMappingTable.txt"):
    st = status_of[f[1]]  # a deviation's mapping is the transitional one; WHATWG is nontransitional
    rows.append((span(f[0])[0], st, "".join(chr(int(h, 16)) for h in f[2].split()) if st == MAPPED else ""))

rows.sort()
# Merge neighbours that say the same thing (ranges, not per-code-point rows).
merged = []
for r in rows:
    if merged and merged[-1][1] == r[1] and merged[-1][2] == r[2] and r[1] != MAPPED:
        continue
    if merged and merged[-1][1] == r[1] == MAPPED and merged[-1][2] == r[2]:
        continue
    merged.append(r)
assert merged[0][0] == 0

pool, offsets = [], {}
def intern(s):
    if s not in offsets:
        offsets[s] = sum(len(x.encode("utf-8")) for x in pool)
        pool.append(s)
    return offsets[s]
map_rows = []
for lo, st, m in merged:
    off = intern(m) if st == MAPPED else 0
    n = len(m.encode("utf-8")) if st == MAPPED else 0
    assert n < 256
    map_rows.append((lo, st, off, n))
pool_str = "".join(pool)
assert len(pool_str.encode("utf-8")) < 65536

# ---------------------------------------------------------------- UCD properties
def ranges(prop, skip):
    out, cur = [], None
    for cp in range(MAXCP):
        v = prop(cp)
        if v == skip:
            if cur:
                out.append(cur)
                cur = None
            continue
        if cur and cur[2] == v and cur[1] == cp - 1:
            cur = (cur[0], cp, v)
        else:
            if cur:
                out.append(cur)
            cur = (cp, cp, v)
    if cur:
        out.append(cur)
    return out

cc, bc, marked, decs = {}, {}, set(), {}
first = None
for f in fields("UnicodeData.txt"):
    cp = int(f[0], 16)
    if f[1].endswith(", First>"):
        first = cp
        continue
    for c in range(first if f[1].endswith(", Last>") else cp, cp + 1):
        if 0xD800 <= c <= 0xDFFF:
            continue
        cc[c], bc[c] = int(f[3]), f[4]
        if f[2].startswith("M"):
            marked.add(c)
    if f[5] and not f[5].startswith("<"):
        decs[cp] = [int(x, 16) for x in f[5].split()]
excluded = {c for f in fields("DerivedNormalizationProps.txt") if f[1] == "Full_Composition_Exclusion" for c in span(f[0])}

ccc = ranges(lambda cp: cc.get(cp, 0), 0)

decomp, compose = [], []
for cp, parts in sorted(decs.items()):
    assert 1 <= len(parts) <= 2
    decomp.append((cp, parts[0], parts[1] if len(parts) == 2 else 0))
    if len(parts) == 2 and cp not in excluded:
        compose.append((parts[0], parts[1], cp))
compose.sort()

BIDI = ["L", "R", "AL", "EN", "ES", "ET", "AN", "CS", "NSM", "BN", "B", "S", "WS", "ON",
        "LRE", "LRO", "RLE", "RLO", "PDF", "LRI", "RLI", "FSI", "PDI"]
bidi = ranges(lambda cp: BIDI.index(bc.get(cp, "L")), 0)

marks = [(a, b) for a, b, _ in ranges(lambda cp: 1 if cp in marked else 0, 0)]

JT = {"L": 1, "D": 2, "R": 3, "T": 4}  # Join_Causing (C) is not in RFC 5892's ContextJ regex
jtab = {c: JT[f[1]] for f in fields("DerivedJoiningType.txt") if f[1] in JT for c in span(f[0])}
joining = ranges(lambda cp: jtab.get(cp, 0), 0)

# ---------------------------------------------------------------- emit
def lit(s):
    o = []
    for c in s:
        if c.isascii() and (c.isalnum() or c in " !#$%&()*+,-./:;<=>?@[]^_`{|}~'"):
            o.append(c)
        else:
            o.append("\\u{%x}" % ord(c))
    return '"' + "".join(o) + '"'

w = sys.stdout.write
w("// @generated by tools/gen_idna.py — DATA ONLY, do not edit. Unicode %s.\n" % UNICODE)
for name in sorted(PINS):
    w("// %s sha256 %s\n" % (name, PINS[name]))
w("#![allow(dead_code, clippy::unreadable_literal)]\n\n")
w("pub const VALID: u8 = 0;\npub const IGNORED: u8 = 1;\npub const MAPPED: u8 = 2;\npub const DEVIATION: u8 = 3;\npub const DISALLOWED: u8 = 4;\n\n")
w("/// `(first code point, status, byte offset into MAP_POOL, byte length)`; a row covers up to the next row's start.\n")
w("pub static MAP: &[(u32, u8, u16, u8)] = &[\n")
for r in map_rows:
    w("    (0x%X, %d, %d, %d),\n" % r)
w("];\n\n/// The mapping strings, concatenated.\npub static MAP_POOL: &str = %s;\n\n" % lit(pool_str))
w("/// `(first, last, Canonical_Combining_Class)` for ccc != 0.\npub static CCC: &[(u32, u32, u8)] = &[\n")
for r in ccc:
    w("    (0x%X, 0x%X, %d),\n" % r)
w("];\n\n/// `(code point, first, second or 0)` — canonical Decomposition_Mapping (one level; applied recursively).\n")
w("pub static DECOMP: &[(u32, u32, u32)] = &[\n")
for r in decomp:
    w("    (0x%X, 0x%X, 0x%X),\n" % r)
w("];\n\n/// `(first, second, primary composite)` sorted by `(first, second)` — exclusions already removed.\n")
w("pub static COMPOSE: &[(u32, u32, u32)] = &[\n")
for r in compose:
    w("    (0x%X, 0x%X, 0x%X),\n" % r)
w("];\n\n/// Bidi_Class values, indexed by the third field of BIDI.\n")
w("pub static BIDI_NAMES: &[&str] = &[%s];\n" % ", ".join('"%s"' % b for b in BIDI))
w("/// `(first, last, Bidi_Class index)` for every class other than L (index 0).\npub static BIDI: &[(u32, u32, u8)] = &[\n")
for r in bidi:
    w("    (0x%X, 0x%X, %d),\n" % r)
w("];\n\n/// `(first, last)` with General_Category Mn, Mc or Me.\npub static MARKS: &[(u32, u32)] = &[\n")
for r in marks:
    w("    (0x%X, 0x%X),\n" % r)
w("];\n\n/// `(first, last, Joining_Type)`: 1 = L, 2 = D, 3 = R, 4 = T; absent = U (or C).\npub static JOINING: &[(u32, u32, u8)] = &[\n")
for r in joining:
    w("    (0x%X, 0x%X, %d),\n" % r)
w("];\n")
