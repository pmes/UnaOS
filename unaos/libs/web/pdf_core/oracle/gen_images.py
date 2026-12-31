#!/usr/bin/env python3
"""The JPEG 2000 and fax answers of tests/{jpx,render,fax}.rs, written by OpenJPEG and libtiff through ImageMagick.

  python3 oracle/gen_images.py <magick>        (from pdf_core; rewrites the hex constants in the three tests)

Used last: ImageMagick 7.1.2-39 (Q16-HDRI), OpenJPEG 2.5.4, libtiff 4.7.2. The pictures are the formulas in the tests.
"""
import re, subprocess, sys, tempfile
from pathlib import Path

magick, d, T = sys.argv[1], Path(tempfile.mkdtemp()), Path(__file__).resolve().parent.parent / "tests"


def pnm(name, w, h, comps, px):
    (d / name).write_bytes(b"P%d\n%d %d\n255\n" % (6 if comps == 3 else 5, w, h) + bytes(px))


def jp2(src, ext, *defs):
    out = d / ("o." + ext)
    subprocess.run([magick, d / src, *sum((["-define", "jp2:" + x] for x in defs), []), out], check=True)
    return out.read_bytes()


def fax(rows, kind):
    w = len(rows[0])
    bits = b"".join(int("".join("1" if b else "0" for b in r).ljust((w + 7) // 8 * 8, "0"), 2).to_bytes((w + 7) // 8, "big") for r in rows)
    (d / "f.pbm").write_bytes(b"P4\n%d %d\n" % (w, len(rows)) + bits)
    subprocess.run([magick, d / "f.pbm", "-define", "tiff:photometric=min-is-white", "-define", "tiff:rows-per-strip=64",
                    "-compress", kind, d / "f.tif"], check=True)
    t = (d / "f.tif").read_bytes()
    e = "<" if t[:2] == b"II" else ">"
    n = lambda o, k: int.from_bytes(t[o:o + k], "little" if e == "<" else "big")
    ifd = n(4, 4)
    tag = {n(o, 2): n(o + 8, 2 if n(o + 2, 2) == 3 else 4) for o in range(ifd + 2, ifd + 2 + 12 * n(ifd, 2), 12)}
    assert tag[262] == 0 and tag.get(266, 1) == 1, "not min-is-white, or the bits are turned"
    assert tag[278] >= len(rows), "more than one strip"
    return t[tag[273]:tag[273] + tag[279]]


grid = lambda n: ((x, y) for y in range(n) for x in range(n))
pnm("g.pgm", 12, 12, 1, [(x * 21 + y * 7 + (x * y) % 5 * 9) & 255 for x, y in grid(12)])
pnm("c.ppm", 12, 12, 3, [v for x, y in grid(12) for v in ((x * 20 + 3) & 255, (y * 19 + 5) & 255, ((x ^ y) * 17 + x * y) & 255)])
pnm("c4.ppm", 4, 4, 3, [v for x, y in grid(4) for v in (60 * x + 20, 70 * y + 10, 30 * (x + y) + 5)])
pnm("g4.pgm", 4, 4, 1, [50 * x + 12 * y + 3 for x, y in grid(4)])


def big():
    for y in range(64):
        px, black = [], False
        for r in (y, y, 64 * (y % 27 + 1) + (63 - y), 64 * ((y + 13) % 27 + 1) + (y % 7), 1792 + 64 * (y % 13), 5):
            px += [black] * r
            black = not black
        yield (px + [black] * 6000)[:6000]


small = [[r >> (15 - x) & 1 == 1 for x in range(16)] for r in (0x1fc0, 0x1fc8, 0x1fc0, 0x1fc0)]


def put(file, start, data, concat):
    """replaces the hex that follows `start`"""
    s = (T / file).read_text()
    i = s.index(start) + len(start)
    h = data.hex()
    if concat:
        pad = re.match(r"\n( *)", s[i:]).group(1)
        j = re.compile(r"\n *\)").search(s, i).start()
        new = "".join(f'\n{pad}"{h[k:k + 96]}",' for k in range(0, len(h), 96))
    else:
        j = s.index('"', i)
        new = "\\\n    ".join(h[k:k + 95] for k in range(0, len(h), 95))
    same = "".join(re.findall(r"[0-9a-f]", s[i:j])) == h
    print("same" if same else "NEW ", file, start[:32])
    if not same:
        (T / file).write_text(s[:i] + new + s[j:])


R, L = "number-resolutions=2", "concat!("
for name, data in (("GREY_12", jp2("g.pgm", "j2k", "number-resolutions=3")), ("RGB_12_JP2", jp2("c.ppm", "jp2", R)),
                   ("RGB_12_RPCL", jp2("c.ppm", "j2k", "progression-order=RPCL", "quality-layers=3", "quality=25,35,0")),
                   ("RGB_12_RLCP", jp2("c.ppm", "j2k", "progression-order=RLCP", "quality-layers=2", "quality=30,0"))):
    put("jpx.rs", f"const OPJ_{name}: &str = {L}", data, True)
put("render.rs", f"let im1 = unhex({L}", jp2("c4.ppm", "j2k", R), True)
put("render.rs", f"let im2 = unhex({L}", jp2("g4.pgm", "jp2", R), True)
for size, rows in (("SMALL", small), ("BIG", list(big()))):
    for g, kind in (("G3", "Fax"), ("G4", "Group4")):
        put("fax.rs", f'const LIBTIFF_{g}_{size}: &str = "', fax(rows, kind), False)
