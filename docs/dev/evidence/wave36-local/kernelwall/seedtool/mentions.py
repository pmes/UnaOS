import re, os
def modsegs(f):
    s = f[:-3].split('/')
    if s[-1] in ('mod', 'lib', 'main'):
        s = s[:-1]
    return s
def mod_patterns(appfiles, pathdecl):
    out = {}
    for f in appfiles:
        if not f.endswith('.rs'): continue
        s = modsegs(f)
        if not s: continue
        decl = pathdecl.get(f)
        if decl:
            par = decl          # (declaring module segs)
            segs = list(decl) + [s[-1]]
        else:
            segs = s
        out[f] = segs
    return out
def count_mentions(code, pats, me):
    mine = modsegs(me)
    hit = {}
    for f, segs in pats.items():
        last = segs[-1]
        if last not in code: continue
        parents = {segs[-2] if len(segs) > 1 else 'crate'}
        if mine[:-1] == segs[:-1]: parents.add('super')       # a sibling
        if mine == segs[:-1]: parents.add('self')               # the parent module itself
        par = '|'.join(re.escape(p) for p in sorted(parents))
        full = len(re.findall(r'(?<![\w])(?:' + par + r')\s*::\s*' + last + r'(?![\w])', code))
        brace = re.findall(r'(?<![\w])(?:' + par + r')\s*::\s*\{([^{}]*)\}', code)
        bn = sum(len(re.findall(r'(?<![\w:])' + last + r'(?![\w])', b)) for b in brace)
        bare = 0
        if mine == segs[:-1]:   # the parent names its child bare: `vplay::x`
            bare = len(re.findall(r'(?<![\w:])' + last + r'\s*::', code))
        elif full or bn:
            if re.search(r'\buse\s[^;]*(?<![\w])' + last + r'\s*(?:;|,|\}|\s+as\b)', code):
                bare = len(re.findall(r'(?<![\w:])' + last + r'\s*::', code))
        k = full + bn + bare
        if k: hit[f] = k
    return hit
