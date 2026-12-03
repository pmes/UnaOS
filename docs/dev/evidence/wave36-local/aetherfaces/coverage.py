#!/usr/bin/env python3
# AETHERFACES2 (LEDGER SR10255) D3 evidence: per app, the code points its faces can draw AFTER this pass (the faces its
# chain holds: the repo's vendored faces + the build host's optional Noto script faces) vs BEFORE (base 99a98dab6: the
# DejaVu faces each app loaded), and the assigned BMP + SMP code points NO face of the table covers, by Unicode block.
# Reads each face's cmap (formats 4 and 12; a .ttc's face 0) with no third-party module. Run from the repo root:
#   python3 -I docs/dev/evidence/wave36-local/aetherfaces/coverage.py
import struct, sys, unicodedata, os

def cmap(path):
    d = open(path, 'rb').read()
    base = 0
    if d[:4] == b'ttcf':
        base = struct.unpack('>I', d[12:16])[0]
    n = struct.unpack('>H', d[base + 4:base + 6])[0]
    tables = {}
    for i in range(n):
        tag, _, off, ln = struct.unpack('>4sIII', d[base + 12 + 16 * i:base + 28 + 16 * i])
        tables[tag] = (off, ln)
    off = tables[b'cmap'][0]
    nsub = struct.unpack('>H', d[off + 2:off + 4])[0]
    best = None
    for i in range(nsub):
        pid, eid, so = struct.unpack('>HHI', d[off + 4 + 8 * i:off + 12 + 8 * i])
        fmt = struct.unpack('>H', d[off + so:off + so + 2])[0]
        rank = {12: 2, 4: 1}.get(fmt, 0)
        if rank and (best is None or rank > best[0]):
            best = (rank, off + so, fmt)
    out = set()
    _, s, fmt = best
    if fmt == 12:
        ng = struct.unpack('>I', d[s + 12:s + 16])[0]
        for k in range(ng):
            a, b, g = struct.unpack('>III', d[s + 16 + 12 * k:s + 28 + 12 * k])
            for c in range(a, b + 1):
                if g + (c - a):
                    out.add(c)
    else:
        segx2 = struct.unpack('>H', d[s + 6:s + 8])[0]
        seg = segx2 // 2
        ends = struct.unpack('>%dH' % seg, d[s + 14:s + 14 + segx2])
        starts = struct.unpack('>%dH' % seg, d[s + 16 + segx2:s + 16 + 2 * segx2])
        deltas = struct.unpack('>%dh' % seg, d[s + 16 + 2 * segx2:s + 16 + 3 * segx2])
        ro_at = s + 16 + 3 * segx2
        ros = struct.unpack('>%dH' % seg, d[ro_at:ro_at + segx2])
        for i in range(seg):
            for c in range(starts[i], ends[i] + 1):
                if c == 0xFFFF:
                    continue
                if ros[i] == 0:
                    g = (c + deltas[i]) & 0xFFFF
                else:
                    ga = ro_at + 2 * i + ros[i] + 2 * (c - starts[i])
                    g = struct.unpack('>H', d[ga:ga + 2])[0]
                    if g:
                        g = (g + deltas[i]) & 0xFFFF
                if g:
                    out.add(c)
    return out

BLOCKS = [
    (0x0000, 0x007F, 'Basic Latin'), (0x0080, 0x00FF, 'Latin-1 Supplement'), (0x0100, 0x024F, 'Latin Extended-A/B'),
    (0x0250, 0x02FF, 'IPA / Spacing Modifiers'), (0x0300, 0x036F, 'Combining Diacritics'), (0x0370, 0x03FF, 'Greek'),
    (0x0400, 0x052F, 'Cyrillic'), (0x0530, 0x058F, 'Armenian'), (0x0590, 0x05FF, 'Hebrew'), (0x0600, 0x06FF, 'Arabic'),
    (0x0700, 0x074F, 'Syriac'), (0x0750, 0x077F, 'Arabic Supplement'), (0x0780, 0x07BF, 'Thaana'), (0x07C0, 0x08FF, "NKo..Arabic Ext"),
    (0x0900, 0x097F, 'Devanagari'), (0x0980, 0x0DFF, 'Bengali..Sinhala (Indic)'), (0x0E00, 0x0E7F, 'Thai'), (0x0E80, 0x0EFF, 'Lao'),
    (0x0F00, 0x0FFF, 'Tibetan'), (0x1000, 0x109F, 'Myanmar'), (0x10A0, 0x10FF, 'Georgian'), (0x1100, 0x11FF, 'Hangul Jamo'),
    (0x1200, 0x139F, 'Ethiopic'), (0x13A0, 0x13FF, 'Cherokee'), (0x1400, 0x167F, 'Canadian Syllabics'), (0x1680, 0x17FF, 'Ogham..Khmer'),
    (0x1800, 0x1CFF, 'Mongolian..Vedic'), (0x1D00, 0x1DFF, 'Phonetic Ext'), (0x1E00, 0x1EFF, 'Latin Extended Additional'),
    (0x1F00, 0x1FFF, 'Greek Extended'), (0x2000, 0x206F, 'General Punctuation'), (0x2070, 0x209F, 'Super/Subscripts'),
    (0x20A0, 0x20CF, 'Currency'), (0x20D0, 0x20FF, 'Combining for Symbols'), (0x2100, 0x214F, 'Letterlike'),
    (0x2150, 0x218F, 'Number Forms'), (0x2190, 0x21FF, 'Arrows'), (0x2200, 0x22FF, 'Math Operators'), (0x2300, 0x23FF, 'Misc Technical'),
    (0x2400, 0x24FF, 'Control Pictures / Enclosed'), (0x2500, 0x257F, 'Box Drawing'), (0x2580, 0x259F, 'Block Elements'),
    (0x25A0, 0x25FF, 'Geometric Shapes'), (0x2600, 0x26FF, 'Misc Symbols'), (0x2700, 0x27BF, 'Dingbats'), (0x27C0, 0x27FF, 'Math A / Arrows A'),
    (0x2800, 0x28FF, 'Braille'), (0x2900, 0x2BFF, 'Arrows B..Misc Symbols+Arrows'), (0x2C00, 0x2DFF, 'Glagolitic..Ethiopic Ext'),
    (0x2E00, 0x2E7F, 'Supplemental Punctuation'), (0x2E80, 0x2FFF, 'CJK Radicals'), (0x3000, 0x303F, 'CJK Symbols'),
    (0x3040, 0x30FF, 'Hiragana / Katakana'), (0x3100, 0x33FF, 'Bopomofo..CJK Compat'), (0x3400, 0x4DBF, 'CJK Ext A'),
    (0x4DC0, 0x4DFF, 'Yijing'), (0x4E00, 0x9FFF, 'CJK Unified'), (0xA000, 0xA4CF, 'Yi'), (0xA4D0, 0xABFF, 'Lisu..Meetei'),
    (0xAC00, 0xD7FF, 'Hangul Syllables'), (0xE000, 0xF8FF, 'Private Use'), (0xF900, 0xFAFF, 'CJK Compat Ideographs'),
    (0xFB00, 0xFDFF, 'Alphabetic Presentation / Arabic Pres A'), (0xFE00, 0xFE6F, 'Variation Sel / Forms'),
    (0xFE70, 0xFEFF, 'Arabic Pres B'), (0xFF00, 0xFFEF, 'Halfwidth / Fullwidth'), (0xFFF0, 0xFFFF, 'Specials'),
    (0x10000, 0x1F0FF, 'SMP scripts / symbols'), (0x1F100, 0x1F1FF, 'Enclosed Alphanumeric Supplement'),
    (0x1F300, 0x1FAFF, 'Emoji / Pictographs'), (0x20000, 0x3FFFF, 'CJK Ext B+'),
]

def block(c):
    for a, b, n in BLOCKS:
        if a <= c <= b:
            return n
    return 'other'

ROOT = os.getcwd()
V = lambda rel: os.path.join(ROOT, 'fonts', rel)
H = lambda f: os.path.join('/usr/share/fonts/truetype/noto', f)
DJ = lambda f: os.path.join('/usr/share/fonts/truetype/dejavu', f)
inter, jbm, noto = V('inter/InterVariable.ttf'), V('jetbrains-mono/JetBrainsMono-Variable.ttf'), V('noto-sans/NotoSans-Variable.ttf')
scripts = [H(f) for f in ['NotoSansArabic-Regular.ttf', 'NotoSansHebrew-Regular.ttf', 'NotoSansDevanagari-Regular.ttf', 'NotoSansThai-Regular.ttf']]
scripts = [s for s in scripts if os.path.exists(s)]
cjk = [p for p in ['/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc'] if os.path.exists(p)]
cache = {}
def cov(paths):
    out = set()
    for p in paths:
        if p not in cache:
            cache[p] = cmap(p)
        out |= cache[p]
    return out

def assigned(c):
    try:
        cat = unicodedata.category(chr(c))
    except ValueError:
        return False
    return cat not in ('Cn', 'Co', 'Cs', 'Cc')
universe = {c for c in range(0x20, 0x30000) if assigned(c)}

chain = [noto] + scripts
apps = {
    'kernel desktop (eager, every row incl. CJK late)': ([inter, jbm] + chain + cjk, None),
    'AETHER.ELF (eager: Sans Mono + chain; .ttc skipped)': ([inter, jbm] + chain, [DJ('DejaVuSans.ttf'), DJ('DejaVuSans-Bold.ttf'), DJ('DejaVuSansMono.ttf'), DJ('DejaVuSansMono-Bold.ttf')]),
    'LUMEN.ELF (Sans Mono + lazy chain; transcript ASCII)': ([inter, jbm] + chain, [DJ('DejaVuSans.ttf'), DJ('DejaVuSansMono.ttf')]),
    'MIDDEN.ELF / UNA.ELF (Mono + lazy chain)': ([jbm] + chain, [DJ('DejaVuSansMono.ttf')]),
    'tip 1f053f240 MIDDEN/UNA (load_first: Mono only)': ([jbm], None),
}
print('host script faces found:', [os.path.basename(s) for s in scripts], 'cjk:', [os.path.basename(c) for c in cjk])
print('assigned code points considered (U+0020..U+2FFFF, no Cn/Co/Cs/Cc):', len(universe))
for name, (after, before) in apps.items():
    a = cov(after) & universe
    line = f'{name}: drawable={len(a)}'
    if before and all(os.path.exists(p) for p in before):
        b = cov(before) & universe
        line += f' base(DejaVu)={len(b)} gained={len(a - b)} lost-vs-base={len(b - a)}'
    print(line)
    if before and all(os.path.exists(p) for p in before):
        lost = cov(before) & universe - a
        by = {}
        for c in lost:
            by[block(c)] = by.get(block(c), 0) + 1
        if by:
            print('   lost vs base, by block:', ', '.join(f'{k} {v}' for k, v in sorted(by.items(), key=lambda kv: -kv[1])[:14]))
everything = cov([inter, jbm] + chain + cjk) & universe
missing = universe - everything
by = {}
for c in missing:
    by[block(c)] = by.get(block(c), 0) + 1
print(f'NO face of the table covers: {len(missing)} code points; by block (largest first):')
for k, v in sorted(by.items(), key=lambda kv: -kv[1]):
    print(f'   {k}: {v}')
