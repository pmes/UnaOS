# NV2 (SR1390), the seat's grant: every host refusal of an EditError built as `format!("{x}: {e}")` calls timeline_core's ONE
# text, `editor::refusal_note` (STRIAKBANDREFUSAL SR9156), so both faces show one sentence. Line-addressed; `--reverse` undoes.
import re,sys
P='/home/user/exec/striahostroads/handlers/stria/src/nle_face.rs'
HITS=[3169,3802,5260,5442,7805,8351,9272,9712,10024,13532,14001,14495,14632,14689,14715,14837,14862,14943,15109,15846,16201,16356,16765,16801,19839]
TAG=' // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)'
L=open(P).read().split('\n'); rev='--reverse' in sys.argv
for h in HITS:
    s=L[h-1]
    if rev:
        assert s.endswith(TAG),h; s=s[:-len(TAG)]
        m=re.search(r'timeline_core::editor::refusal_note\((&?)(\w+), (&?)e\)',s); assert m,h
        L[h-1]=s.replace(m.group(0),'format!("{'+m.group(2)+'}: {e}")'); continue
    m=re.search(r'format!\("\{(\w+)\}: \{e\}"\)',s); assert m and s.count(m.group(0))==1,(h,s[:90])
    x=m.group(1); arg = x if x in ('v','w') else '&'+x
    eref = 'e' if h==19839 else '&e'
    L[h-1]=s.replace(m.group(0),f'timeline_core::editor::refusal_note({arg}, {eref})')+TAG
open(P,'w').write('\n'.join(L)); print('ok', 'reverse' if rev else 'forward', len(HITS))
