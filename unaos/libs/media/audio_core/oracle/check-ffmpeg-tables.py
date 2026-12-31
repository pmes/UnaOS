#!/usr/bin/env python3
# SPDX-License-Identifier: LGPL-3.0-or-later
"""Compare src/aac/tables.rs with the same tables in an FFmpeg source tree (9.1 or newer).

  python3 oracle/check-ffmpeg-tables.py <ffmpeg>/libavcodec

FFmpeg 9.1 keeps the SBR and PS codebooks as (symbol, length) lists in code order, so their codes are rebuilt here
(canonical: each code is the one before it plus one at its own length). Everything else is looked for as a run of values.
Prints what does not agree and exits 1 for it."""
import glob, math, os, re, sys

HERE = os.path.dirname(os.path.abspath(__file__))
NUM = re.compile(r"(?<![\w.])-?(?:0[xX][0-9a-fA-F]+|\d+\.\d*(?:[eE][-+]?\d+)?|\d+)")


def nums(t):
    t = re.sub(r"(\.\d*)[fF]\b", r"\1", t)
    return [round(float(int(x, 16) if "x" in x.lower() else float(x)), 14) for x in NUM.findall(t)]


def c_arrays(top):
    out = {}
    for f in sorted(glob.glob(top + "/aac*.[ch]") + glob.glob(top + "/sbr*.[ch]") + glob.glob(top + "/aac/aacdec_tab.c")):
        t = re.sub(r"/\*.*?\*/|//[^\n]*", "", open(f).read(), flags=re.S)
        for m in re.finditer(r"(\w+)\)*\s*(?:\[[^\]]*\]\s*)+=\s*\{", t):
            depth, i = 1, m.end()
            while depth:
                depth += {"{": 1, "}": -1}.get(t[i], 0)
                i += 1
            out.setdefault(m.group(1), nums(re.sub(r"\b[A-Za-z_]\w*\(|\)", "", t[m.end():i])))
    return out


def holds(b, a):
    return any(b[i:i + len(a)] == a for i in range(len(b) - len(a) + 1))


def main():
    src = re.sub(r"//[^\n]*", "", open(HERE + "/../src/aac/tables.rs").read())
    ours = {m.group(1): nums(m.group(2)) for m in re.finditer(r"pub static (\w+): [^=]*= (\[.*?\]);", src, re.S)}
    c, bad, done = c_arrays(sys.argv[1]), [], 0
    for tab, prefix in (("sbr_huffman_tab", "SBR_"), ("aacps_huff_tabs", "PS_")):
        flat, at = c[tab], 0
        for name in [k[:-5] for k in ours if k.startswith(prefix) and k.endswith("_BITS")]:
            bits, codes = ours.pop(name + "_BITS"), ours.pop(name + "_CODES")
            code, got = 0, {}
            for _ in bits:
                sym, ln = int(flat[at]), int(flat[at + 1])
                got[sym], code, at = (code >> (32 - ln), ln), code + (1 << (32 - ln)), at + 2
            want = [got[k] for k in sorted(got)]
            done += 1
            if code != 1 << 32 or want != list(zip(codes, bits)):
                bad.append(name)
    qmf, acos, offset = ours.pop("SBR_QMF_C"), ours.pop("PS_ACOS_ICC_INVQ"), ours.pop("PS_HUFF_OFFSET")
    if [abs(x) for x in qmf] != [abs(x) for x in c["sbr_qmf_window_us"]]:  # signs: see SBR_QMF_C
        bad.append("SBR_QMF_C")
    if [-x for x in c["huff_offset"]] != offset:
        bad.append("PS_HUFF_OFFSET")
    # computed in FFmpeg too (acosf); the Rust source names pi and pi/2 by constant, so those two are not numbers here
    want = [math.acos(x) for x in ours["PS_ICC_INVQ"]]
    if not all(any(abs(w - a) < 1e-6 for a in acos) for w in want if w not in (math.pi, math.pi / 2)):
        bad.append("PS_ACOS_ICC_INVQ")
    done += 3
    for name, a in ours.items():
        if len(a) < 5:  # three all-pass constants and lists of names
            continue
        done += 1
        if not any(holds(b, a) or holds(b[::2], a) or holds(b[1::2], a) for b in c.values()):
            bad.append(name)
    print(f"{done} tables compared, {len(bad)} not the same{': ' if bad else ''}{', '.join(bad)}")
    return bool(bad)


sys.exit(main())
