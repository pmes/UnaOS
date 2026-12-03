#!/usr/bin/env python3
# STRIAFACENOTES (LEDGER SR1320) — THE one field-path rename for the message row's storage move (timeline_core::face::NoteState).
# usage: rename-notes.py forward|reverse <file>...   (in place; prints the count of rewritten lines per file)
# forward: `<recv>.last_error` -> `<recv>.notes.error`, `<recv>.note` -> `<recv>.notes.note`, `<recv>.xform_note` ->
# `<recv>.notes.xform`, `<recv>.preset_note` -> `<recv>.notes.preset`; reverse undoes exactly that. CODE ONLY: the text after a
# line's first `//` outside a string literal is never touched; the receivers `watch_seen` (its own `note` field) and `Face`
# (prose) are skipped. Re-apply it across a merge of a branch that still names the old fields (the seat's fold).
import re, sys
FWD = [(r'\.last_error\b', '.notes.error'), (r'\.xform_note\b', '.notes.xform'), (r'\.preset_note\b', '.notes.preset'), (r'\.note\b', '.notes.note')]
REV = [(r'\.notes\.error\b', '.last_error'), (r'\.notes\.xform\b', '.xform_note'), (r'\.notes\.preset\b', '.preset_note'), (r'\.notes\.note\b', '.note')]
SKIP = re.compile(r'\b(watch_seen|Face)$')
def code_end(line):
    i, q = 0, None
    while i < len(line):
        c = line[i]
        if q:
            if c == '\\': i += 2; continue
            if c == q: q = None
        elif c == '"': q = '"'
        elif c == "'" and re.match(r"'(\\.|[^'\\])'", line[i:]): i += len(re.match(r"'(\\.|[^'\\])'", line[i:]).group(0)); continue
        elif line.startswith('//', i): return i
        i += 1
    return len(line)
def apply(code, rules):
    for pat, rep in rules:
        out, last = [], 0
        for m in re.finditer(pat, code):
            if SKIP.search(code[:m.start()]): continue
            out.append(code[last:m.start()]); out.append(rep); last = m.end()
        out.append(code[last:]); code = ''.join(out)
    return code
mode, files = sys.argv[1], sys.argv[2:]
rules = FWD if mode == 'forward' else REV
for f in files:
    lines = open(f).read().split('\n'); n = 0
    for k, l in enumerate(lines):
        e = code_end(l); c = apply(l[:e], rules)
        if c != l[:e]: lines[k] = c + l[e:]; n += 1
    open(f, 'w').write('\n'.join(lines)); print(f"{mode} {f}: {n} lines")
