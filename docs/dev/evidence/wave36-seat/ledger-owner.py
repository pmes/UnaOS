#!/usr/bin/env python3
"""Ledger owner cells: a row whose `owner` cell does not begin with a track gets the track of its id's seat prefix
in front, the old text kept in parentheses. Rows with a field count other than the header's are left alone."""
import sys,re,collections
OW={"orin","pi","rmbp","shared-gate","zenbook"}
SEAT={"SR":"rmbp","SP":"pi","SO":"orin"}
p=sys.argv[1]; out=[]; n=collections.Counter(); hdr=None
for l in open(p):
    s=l.rstrip('\n')
    if s.startswith('| id |'): hdr=[x.strip() for x in s.strip().strip('|').split('|')]
    if hdr and 'owner' in hdr and s.startswith('| S') :
        parts=s.split('|')
        cells=parts[1:-1]
        m=re.match(r'\s*(S[RPO])\d+',cells[0])
        if len(cells)==len(hdr) and m:
            i=hdr.index('owner'); ow=cells[i].strip()
            fw=ow.split()[0].strip(',;') if ow else ''
            if fw not in OW:
                cells[i]=f" {SEAT[m.group(1)]} ({ow}) " if ow else f" {SEAT[m.group(1)]} "
                n[SEAT[m.group(1)]]+=1
                s='|'.join([parts[0]]+cells+[parts[-1]])
        elif len(cells)!=len(hdr): n['skipped-fieldcount']+=1
        elif not m: n['skipped-plain-S']+=1
    out.append(s+'\n')
open(p,'w').write(''.join(out)); print(dict(n))
