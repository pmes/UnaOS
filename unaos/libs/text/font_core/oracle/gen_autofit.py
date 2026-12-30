#!/usr/bin/env python3
"""FONTHINT (SR62): generate src/hint/autofit_tables.rs — the script / style / blue-string / Unicode-range DATA
the light autohinter needs, read from a FreeType 2.15.0 source tree (src/autofit/{afblue.dat,afscript.h,
afranges.c,afstyles.h,afadjust.[ch]}). Only data crosses over (character strings, code-point ranges, style order,
which characters carry which accents); the algorithm is font_core's own Rust (src/hint/autofit.rs). Usage:

    gen_autofit.py <freetype2-source-root> > src/hint/autofit_tables.rs

The source used is the freetype-2.15.0 release archive; see oracle/vectors.txt.
"""
import re, sys, os

root = sys.argv[1]
af = os.path.join(root, 'src', 'autofit')

def strip_c_comments(s):
    return re.sub(r'/\*.*?\*/', '', s, flags=re.S)

# ---- afblue.dat: strings and stringsets
dat = open(os.path.join(af, 'afblue.dat'), encoding='utf-8').read().split('\n')
strings, stringsets = {}, {}
section = None; cur = None
skip = []  # preprocessor state: options FreeType leaves undefined by default are skipped
OFF = {'AF_CONFIG_OPTION_CJK_BLUE_HANI_VERT'}
for line in dat:
    t = line.strip()
    if t.startswith('#'):
        w = t.split()
        if w[0] in ('#ifdef', '#if'):
            skip.append(len(w) > 1 and w[1] in OFF)
        elif w[0] == '#ifndef':
            skip.append(False)
        elif w[0] == '#endif' and skip:
            skip.pop()
        continue
    if any(skip) or t.startswith('//') or not t:
        continue
    if t.endswith(':') and len(t.split()) == 3:
        section = t.split()[0]; cur = None; continue
    if section == 'AF_BLUE_STRING_ENUM':
        if t.startswith('"'):
            strings[cur] += t[1:-1]
        else:
            cur = t; strings[cur] = ''
    elif section == 'AF_BLUE_STRINGSET_ENUM':
        if t.startswith('{'):
            stringsets[cur].append(t)
        elif t.startswith('AF_BLUE_PROPERTY') or t.startswith('|'):
            stringsets[cur][-1] += ' ' + t
        else:
            cur = t; stringsets[cur] = []
props = {'AF_BLUE_PROPERTY_LATIN_TOP': 1, 'AF_BLUE_PROPERTY_LATIN_SUB_TOP': 2, 'AF_BLUE_PROPERTY_LATIN_NEUTRAL': 4,
         'AF_BLUE_PROPERTY_LATIN_X_HEIGHT': 8, 'AF_BLUE_PROPERTY_LATIN_LONG': 16,
         'AF_BLUE_PROPERTY_LATIN_CAPITAL_BOTTOM': 32, 'AF_BLUE_PROPERTY_LATIN_SMALL_BOTTOM': 64,
         'AF_BLUE_PROPERTY_CJK_TOP': 1, 'AF_BLUE_PROPERTY_CJK_HORIZ': 2, 'AF_BLUE_PROPERTY_CJK_RIGHT': 1}
sets = {}
for name, recs in stringsets.items():
    out = []
    for r in recs:
        body = ' '.join(r.split())
        m = re.match(r'\{\s*(\w+)\s*,\s*(.*?)\s*\}', body)
        sname, p = m.group(1), m.group(2)
        if sname == 'AF_BLUE_STRING_MAX':
            break
        v = 0
        for tok in re.findall(r'\w+', p):
            if tok != '0':
                v |= props[tok]
        out.append((strings[sname], v))
    sets[name] = out

# ---- afscript.h
scr = strip_c_comments(open(os.path.join(af, 'afscript.h'), encoding='latin-1').read())
scripts = []
for m in re.finditer(r'SCRIPT\(\s*(\w+)\s*,\s*(\w+)\s*,\s*"[^"]*"\s*,\s*(\w+)\s*,\s*(\w+)\s*,\s*((?:"[^"]*"\s*)+)\)', scr):
    s, S, hb, h = m.group(1), m.group(2), m.group(3), m.group(4)
    raw = ''.join(re.findall(r'"([^"]*)"', m.group(5)))
    std = bytes(raw, 'latin-1').decode('unicode_escape').encode('latin-1').decode('utf-8')
    scripts.append((s, S, hb, h == 'HINTING_TOP_TO_BOTTOM', std))
script_index = {S: i for i, (s, S, hb, t, std) in enumerate(scripts)}

# ---- afranges.c
rng = strip_c_comments(open(os.path.join(af, 'afranges.c'), encoding='latin-1').read())
ranges = {}
for m in re.finditer(r'af_(\w+?)_(nonbase_)?uniranges\[\]\s*=\s*\{(.*?)\};', rng, flags=re.S):
    key = (m.group(1), bool(m.group(2)))
    ranges[key] = [(int(a, 16), int(b, 16)) for a, b in re.findall(r'AF_UNIRANGE_REC\(\s*(0x[0-9A-Fa-f]+|0)\s*,\s*(0x[0-9A-Fa-f]+|0)\s*\)', m.group(3).replace('(       0', '(0x0').replace('(      0', '(0x0'))
                   if int(a, 16) != 0]

# ---- afstyles.h (expanded in order)
sty = strip_c_comments(open(os.path.join(af, 'afstyles.h'), encoding='latin-1').read())
sty = re.sub(r'#define(?:[^\n]*\\\n)*[^\n]*', '', sty)
latin_cov = ['PETITE_CAPITALS_FROM_CAPITALS', 'SMALL_CAPITALS_FROM_CAPITALS', 'ORDINALS', 'PETITE_CAPITALS',
             'SCIENTIFIC_INFERIORS', 'SMALL_CAPITALS', 'SUBSCRIPT', 'SUPERSCRIPT', 'TITLING', 'DEFAULT']
cov_feat = {'PETITE_CAPITALS_FROM_CAPITALS': ['c2pc'], 'SMALL_CAPITALS_FROM_CAPITALS': ['c2sc'],
            'ORDINALS': ['ordn'], 'PETITE_CAPITALS': ['pcap'], 'SCIENTIFIC_INFERIORS': ['sinf'],
            'SMALL_CAPITALS': ['smcp'], 'SUBSCRIPT': ['subs'], 'SUPERSCRIPT': ['sups'], 'TITLING': ['titl'], 'DEFAULT': []}
styles = []
tok = re.finditer(r'META_STYLE_LATIN\(\s*(\w+)\s*,\s*(\w+)\s*,[^)]*\)|STYLE_DEFAULT_INDIC\(\s*(\w+)\s*,\s*(\w+)\s*,[^)]*\)|'
                  r'STYLE\(\s*(\w+)\s*,\s*\w+\s*,\s*"[^"]*"\s*,\s*AF_WRITING_SYSTEM_(\w+)\s*,\s*AF_SCRIPT_(\w+)\s*,\s*'
                  r'(?:AF_BLUE_STRINGSET_(\w+)|\(AF_Blue_Stringset\)0)\s*,\s*AF_COVERAGE_(\w+)\s*\)', sty)
for m in tok:
    if m.group(1):
        for c in latin_cov:
            styles.append((m.group(1) + '_' + {'PETITE_CAPITALS_FROM_CAPITALS': 'c2cp', 'SMALL_CAPITALS_FROM_CAPITALS': 'c2sc', 'ORDINALS': 'ordn', 'PETITE_CAPITALS': 'pcap', 'SCIENTIFIC_INFERIORS': 'sinf', 'SMALL_CAPITALS': 'smcp', 'SUBSCRIPT': 'subs', 'SUPERSCRIPT': 'sups', 'TITLING': 'titl', 'DEFAULT': 'dflt'}[c], 'LATIN', m.group(2), m.group(2), c))
    elif m.group(3):
        styles.append((m.group(3) + '_dflt', 'INDIC', m.group(4), None, 'DEFAULT'))
    else:
        styles.append((m.group(5), m.group(6), m.group(7), m.group(8), m.group(9)))

# ---- afadjust.[ch]: the accents database. FreeType finds an entry by binary search; one that stands out of order
# (U+0051 in 2.15.0) is never found, so it has no flags there and none here.
adjh = strip_c_comments(open(os.path.join(af, 'afadjust.h'), encoding='utf-8').read())
adjf = {n: int(v, 16) for n, v in re.findall(r'#define\s+(AF_\w+)\s+(0x[0-9A-Fa-f]+)', adjh)}
adjc = strip_c_comments(open(os.path.join(af, 'afadjust.c'), encoding='utf-8').read())
adjc = re.sub(r'^#if 0\n.*?^#endif', '', adjc, flags=re.S | re.M)  # entries FreeType itself leaves out
adjc = adjc[adjc.index('adjustment_database[]'):]
adjc = adjc[:adjc.index('};')]
adj = [(int(c, 16), sum({adjf[t] for t in re.findall(r'AF_\w+', f)}))
       for c, f in re.findall(r'\{\s*(0x[0-9A-Fa-f]+)\s*,\s*([^}]*)\}', adjc)]

def adj_found(cp):
    lo, hi = 0, len(adj) - 1
    while hi >= lo:
        mid = (lo + hi) // 2
        if adj[mid][0] < cp:
            lo = mid + 1
        elif adj[mid][0] > cp:
            hi = mid - 1
        else:
            return True
    return False

adj = [(c, f if adj_found(c) else 0) for c, f in adj]

# HarfBuzz script -> OpenType script tags, in its order (hb_ot_tags_from_script_and_language): the third and second Indic
# shaping tags before the first, else the ISO 15924 code in lower case. HB_SCRIPT_INVALID gives only DFLT, which is left out.
hb2ot = {'HB_SCRIPT_MYANMAR': ['mym2', 'mymr'], 'HB_SCRIPT_LAO': ['lao '], 'HB_SCRIPT_NKO': ['nko '], 'HB_SCRIPT_VAI': ['vai '],
         'HB_SCRIPT_INVALID': []}
for name, new, old in [('BENGALI', 'bng', 'beng'), ('DEVANAGARI', 'dev', 'deva'), ('GUJARATI', 'gjr', 'gujr'),
                       ('GURMUKHI', 'gur', 'guru'), ('KANNADA', 'knd', 'knda'), ('MALAYALAM', 'mlm', 'mlym'),
                       ('ORIYA', 'ory', 'orya'), ('TAMIL', 'tml', 'taml'), ('TELUGU', 'tel', 'telu')]:
    hb2ot['HB_SCRIPT_' + name] = [new + '3', new + '2', old]
for name, tag in [w.split(':') for w in """ADLAM:adlm ARABIC:arab ARMENIAN:armn AVESTAN:avst BAMUM:bamu BUHID:buhd
        CANADIAN_SYLLABICS:cans CARIAN:cari CHAKMA:cakm CHEROKEE:cher COPTIC:copt CYPRIOT:cprt CYRILLIC:cyrl DESERET:dsrt
        ETHIOPIC:ethi GEORGIAN:geor GLAGOLITIC:glag GOTHIC:goth GREEK:grek HAN:hani HANIFI_ROHINGYA:rohg HEBREW:hebr
        KAYAH_LI:kali KHMER:khmr LATIN:latn LIMBU:limb LISU:lisu MEDEFAIDRIN:medf MONGOLIAN:mong OLD_TURKIC:orkh OL_CHIKI:olck
        OSAGE:osge OSMANYA:osma SAURASHTRA:saur SHAVIAN:shaw SINHALA:sinh SUNDANESE:sund SYLOTI_NAGRI:sylo TAI_VIET:tavt
        THAI:thai TIBETAN:tibt TIFINAGH:tfng""".split()]:
    hb2ot['HB_SCRIPT_' + name] = [tag]

def rs(s):
    return '"' + s.replace('\\', '\\\\').replace('"', '\\"') + '"'

o = []
o.append('// @generated by oracle/gen_autofit.py from FreeType 2.15.0 src/autofit (afblue.dat, afscript.h, afranges.c,')
o.append('// afstyles.h, afadjust.c): DATA only — blue strings, standard characters, Unicode ranges, style order, accents. Do not edit.')
o.append('#![allow(clippy::all)]')
o.append('use super::autofit::{Coverage, ScriptRec, StyleRec, WritingSystem};')
o.append('')
o.append('pub static SCRIPTS: &[ScriptRec] = &[')
for s, S, hb, ttb, std in scripts:
    rb = ranges.get((s, False), []); nb = ranges.get((s, True), [])
    tags = hb2ot[hb]
    o.append(f'    ScriptRec {{ name: {rs(s)}, top_to_bottom: {str(ttb).lower()}, standard: {rs(std)}, ot_tags: &[{", ".join(rs(t) for t in tags)}],')
    o.append(f'        ranges: &[{", ".join(f"(0x{a:04X}, 0x{b:04X})" for a, b in rb)}],')
    o.append(f'        nonbase: &[{", ".join(f"(0x{a:04X}, 0x{b:04X})" for a, b in nb)}] }},')
o.append('];')
o.append('')
o.append('pub static STYLES: &[StyleRec] = &[')
for name, ws, S, bss, cov in styles:
    blues = sets.get('AF_BLUE_STRINGSET_' + bss, []) if bss else []
    feats = cov_feat.get(cov, [])
    covv = 'Coverage::Default' if cov == 'DEFAULT' else 'Coverage::Features(&[' + ', '.join(rs(f) for f in feats) + '])'
    ws_v = {'LATIN': 'WritingSystem::Latin', 'CJK': 'WritingSystem::Cjk', 'INDIC': 'WritingSystem::Indic', 'DUMMY': 'WritingSystem::Dummy'}[ws]
    o.append(f'    StyleRec {{ name: {rs(name)}, ws: {ws_v}, script: {script_index[S]}, coverage: {covv},')
    o.append(f'        blues: &[{", ".join(f"({rs(st)}, {p})" for st, p in blues)}] }},')
o.append('];')
idx = {n: i for i, (n, *_r) in enumerate(styles)}
o.append(f'pub const STYLE_NONE_DFLT: usize = {idx["none_dflt"]};')
o.append(f'pub const SCRIPT_LATN: usize = {script_index["LATN"]};')
o.append('/// AF_STYLE_FALLBACK with AF_CONFIG_OPTION_CJK (FreeType\'s default build): uncovered glyphs are hinted as hani.')
o.append(f'pub const STYLE_FALLBACK: usize = {idx["hani_dflt"]};')
o.append('/// `adjustment_database` of afadjust.c: characters with accents, and the ADJUST_/IGNORE_ flags of `accents.rs`.')
o.append('pub static ACCENTS: &[(u16, u16)] = &[')
for i in range(0, len(adj), 8):
    o.append('    ' + ' '.join(f'(0x{c:04X}, 0x{f:X}),' for c, f in adj[i:i + 8]))
o.append('];')
print('\n'.join(o))
