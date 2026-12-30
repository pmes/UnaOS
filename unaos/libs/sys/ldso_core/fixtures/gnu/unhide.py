# SPDX-License-Identifier: GPL-3.0-or-later
# LDSOGNU (SR2145).
# unhide.py <in.a> <out.a>: every hidden global symbol of the archive's objects becomes an ordinary one, so -shared exports it.
import sys,struct
d=bytearray(open(sys.argv[1],'rb').read()); keep=(b'_init',b'_fini',b'_start',b'_DYNAMIC',b'_GLOBAL_OFFSET_TABLE_',b'__ehdr_start')
o=8; n=0
while o<len(d):
    size=int(d[o+48:o+58]); b=o+60; o=b+size+(size&1)
    if d[b:b+4]!=b'\x7fELF': continue
    shoff,=struct.unpack_from('<Q',d,b+40); shn,=struct.unpack_from('<H',d,b+60)
    sh=[struct.unpack_from('<IIQQQQIIQQ',d,b+shoff+i*64) for i in range(shn)]
    for s in sh:
        if s[1]!=2: continue
        st=b+sh[s[6]][4]
        for k in range(s[5]//24):
            e=b+s[4]+k*24; nm,info,oth,_=struct.unpack_from('<IBBH',d,e)
            name=bytes(d[st+nm:d.index(0,st+nm)])
            if info>>4 and oth&3==2 and name not in keep and not name.startswith((b'__start_',b'__stop_',b'__init_array',b'__fini_array',b'__preinit',b'__rela_iplt')):
                d[e+5]=oth&~3; n+=1
open(sys.argv[2],'wb').write(d); print(n)
