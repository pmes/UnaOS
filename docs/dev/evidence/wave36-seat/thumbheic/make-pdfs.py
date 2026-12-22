#!/usr/bin/env python3
"""THUMB-PDF-SPANS (SR1683): make-pdfs.py DIR SCAN.jpg W H: twelve pages of one scan each (a comment makes each its own
bytes), and a page of text of some 200 KB. Classic tables, nothing fetched."""
import sys
d, jpg, w, h = sys.argv[1], open(sys.argv[2], 'rb').read(), int(sys.argv[3]), int(sys.argv[4])
def write(path, objs):
    out, off = bytearray(b'%PDF-1.4\n%\xe2\xe3\xcf\xd3\n'), {}
    for n in sorted(objs):
        off[n] = len(out); x = objs[n]
        out += b'%d 0 obj\n' % n + (x if isinstance(x, bytes) else x[0] + b' /Length %d >>\nstream\n' % len(x[1]) + x[1] + b'\nendstream') + b'\nendobj\n'
    at = len(out); out += b'xref\n0 %d\n0000000000 65535 f \n' % (max(off) + 1) + b''.join(b'%010d 00000 n \n' % off[n] for n in sorted(off))
    out += b'trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n' % (max(off) + 1, at); open(path, 'wb').write(out)
o = {1: b'<< /Type /Catalog /Pages 2 0 R >>', 2: b'<< /Type /Pages /Kids [' + b' '.join(b'%d 0 R' % (3 + 3 * i) for i in range(12)) + b'] /Count 12 /MediaBox [0 0 792 594] >>'}
for i in range(12):
    n = 3 + 3 * i
    o[n] = b'<< /Type /Page /Parent 2 0 R /Resources << /XObject << /I %d 0 R >> >> /Contents %d 0 R >>' % (n + 2, n + 1)
    o[n + 1] = (b'<<', b'q 792 0 0 594 0 0 cm /I Do Q')
    o[n + 2] = (b'<< /Type /XObject /Subtype /Image /Width %d /Height %d /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode' % (w, h), jpg[:2] + b'\xff\xfe\x00\x04%02d' % i + jpg[2:])
write(d + '/scans-12.pdf', o)
t = b'BT /F1 10 Tf 12 TL 50 740 Td\n' + b''.join(b'(Line %d of an ordinary letter, about as long as a printed line of text usually is.) Tj T*\n' % i for i in range(56)) + b'ET\n'
o = {1: b'<< /Type /Catalog /Pages 2 0 R >>', 2: b'<< /Type /Pages /Kids [' + b' '.join(b'%d 0 R' % (4 + 2 * i) for i in range(40)) + b'] /Count 40 /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> >>', 3: b'<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>'}
for i in range(40): o[4 + 2 * i] = b'<< /Type /Page /Parent 2 0 R /Contents %d 0 R >>' % (5 + 2 * i); o[5 + 2 * i] = (b'<<', t)
write(d + '/text-40-pages.pdf', o)
