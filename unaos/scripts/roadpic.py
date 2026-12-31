#!/usr/bin/env python3
"""roadpic.py: is one picture inside another, pixel for pixel? (`arroyo test-road`, SR11012)

  roadpic.py find <screen.png> <piece.png>            exit 0 and its place, or exit 1
  roadpic.py cut <screen.png> <x> <y> <w> <h> <out>   makes a piece, from a screen somebody has looked at
"""
import struct
import sys
import zlib


def read(path):
    """width, height, rows of RGB bytes; 8 bits, RGB or RGBA, not interlaced (what QEMU writes)"""
    d = open(path, 'rb').read()
    if d[:8] != b'\x89PNG\r\n\x1a\n':
        raise SystemExit(f'{path}: not a PNG')
    at, z, w, h, bpp = 8, b'', 0, 0, 0
    while at < len(d):
        n, kind = struct.unpack_from('>I4s', d, at)
        body = d[at + 8:at + 8 + n]
        if kind == b'IHDR':
            w, h, depth, colour, _, _, lace = struct.unpack('>IIBBBBB', body)
            if depth != 8 or colour not in (2, 6) or lace:
                raise SystemExit(f'{path}: PNG form not read here (depth {depth} colour {colour} interlace {lace})')
            bpp = 3 if colour == 2 else 4
        elif kind == b'IDAT':
            z += body
        at += 12 + n
    raw, step, prev, rows = zlib.decompress(z), w * bpp, bytearray(w * bpp), []
    for y in range(h):
        s = y * (step + 1)
        how, row = raw[s], bytearray(raw[s + 1:s + 1 + step])
        for i in range(step if how else 0):
            a = row[i - bpp] if i >= bpp else 0
            b, c = prev[i], prev[i - bpp] if i >= bpp else 0
            if how == 1:
                p = a
            elif how == 2:
                p = b
            elif how == 3:
                p = (a + b) // 2
            else:
                e = a + b - c
                pa, pb, pc = abs(e - a), abs(e - b), abs(e - c)
                p = a if pa <= pb and pa <= pc else b if pb <= pc else c
            row[i] = (row[i] + p) & 255
        prev = row
        rows.append(bytes(row) if bpp == 3 else bytes(v for i, v in enumerate(row) if i % 4 != 3))
    return w, h, rows


def write(path, w, h, rows):
    def chunk(k, b):
        return struct.pack('>I', len(b)) + k + b + struct.pack('>I', zlib.crc32(k + b))
    with open(path, 'wb') as f:
        f.write(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0))
                + chunk(b'IDAT', zlib.compress(b''.join(b'\0' + r for r in rows), 9)) + chunk(b'IEND', b''))


def find(screen, piece):
    sw, sh, s = screen
    pw, ph, p = piece
    for y in range(sh - ph + 1):
        at = s[y].find(p[0])
        while at >= 0:
            if at % 3 == 0 and all(s[y + i][at:at + pw * 3] == p[i] for i in range(1, ph)):
                return at // 3, y
            at = s[y].find(p[0], at + 1)
    return None


def main(a):
    if a[:1] == ['find'] and len(a) == 3:
        at = find(read(a[1]), read(a[2]))
        print('not there' if at is None else f'at {at[0]},{at[1]}')
        return at is None
    if a[:1] == ['cut'] and len(a) == 7:
        w, h, rows = read(a[1])
        x, y, cw, ch = map(int, a[2:6])
        if x + cw > w or y + ch > h:
            raise SystemExit('the piece is outside the picture')
        write(a[6], cw, ch, [r[x * 3:(x + cw) * 3] for r in rows[y:y + ch]])
        return 0
    raise SystemExit(__doc__)


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
