#!/usr/bin/env python3
# STRIAHOSTROADS P (LEDGER SR1355): the field paths of the two host face fields that moved into timeline_core::face:
#   Face.tc         -> Face.core.tc      (face::State::tc, the readout's unit)
#   Face.find_text  -> Face.words.find   (face::WordState::find, the last find-clip text)
# usage: rename-hostroads.py forward|reverse <file>...   Code only: text after `//` is never touched. The receivers renamed are
# `self.`, `f.`, `old.` and the macro's `$f.`; `HostFacts`' own `tc` field (its `impl NoteFacts`, its literal's `tc:` key) is
# skipped by name. `reverse` undoes `forward` byte for byte (the pairs below never occur in the old files).
import re, sys
PAIRS = [(r'(\b(?:self|f|old)|\$f)\.tc\b(?!\s*\()', r'\1.core.tc', r'(\b(?:self|f|old)|\$f)\.core\.tc\b', r'\1.tc'),
         (r'(\b(?:self|f|old)|\$f)\.find_text\b', r'\1.words.find', r'(\b(?:self|f|old)|\$f)\.words\.find\b', r'\1.find_text')]
mode, files = sys.argv[1], sys.argv[2:]
for p in files:
    src = open(p).read().split('\n')
    out = []
    in_hostfacts = False
    for l in src:
        if l.startswith('impl timeline_core::face::NoteFacts for HostFacts'):
            in_hostfacts = True
        elif in_hostfacts and l.startswith('}'):
            in_hostfacts = False
        if in_hostfacts:
            out.append(l)
            continue
        cut = l.find('//')
        code, tail = (l, '') if cut < 0 else (l[:cut], l[cut:])
        for f_pat, f_rep, r_pat, r_rep in PAIRS:
            code = re.sub(f_pat, f_rep, code) if mode == 'forward' else re.sub(r_pat, r_rep, code)
        out.append(code + tail)
    open(p, 'w').write('\n'.join(out))
