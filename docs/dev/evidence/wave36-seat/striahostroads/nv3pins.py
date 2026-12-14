# NV3 (SR1391): the 32 pins the whole binaries measured red, old -> new. Method (SR1356's): each nothing-selected refusal is
# measured where nothing is under the playhead (the playhead past the timeline's end for the pin, put back after); an exact word
# refuses there `NothingUnder` (NV2's Q3), an argument form falls back to its own arm (its old line unchanged), the direct
# fill-gaps walk refuses `NothingUnder`. Line-addressed, bottom-up per file; `--reverse` undoes. (file, first, last, var, [(old, new)])
import sys
W='/home/user/exec/striahostroads/'
C='unaos/libs/media/timeline_core/'; H='handlers/stria/tests/nle.rs'
NU='EditError::NothingUnder'
PINS=[
(C+'src/editor.rs',2347,2347,'st',[('Some(Err(EditError::NoClip))','Some(Err(EditError::NothingUnder))')]),
(C+'src/editor.rs',2508,2508,'st',[('Some(Err(EditError::NoClip))','Some(Err(EditError::NothingUnder))')]),
(C+'src/editor.rs',4350,4350,'st',[]),
(C+'src/editor.rs',5446,5448,'st',[('Some(Err(EditError::NoClip)), "{w}"','Some(Err(EditError::NothingUnder)), "{w}"')]),
(C+'src/editor.rs',5728,5728,'st',[('Some(Err(EditError::NoClip))','Some(Err(EditError::NothingUnder))')]),
(C+'src/lib.rs',8447,8447,'ed',[('Some(Err(EditError::NoClip))','Some(Err(EditError::NothingUnder))')]),
(C+'tests/ops.rs',914,914,'st',[]),
(C+'tests/ops.rs',677,677,'st',[('Some(Err(EditError::NoClip))','Some(Err(EditError::NothingUnder))')]),
(C+'tests/ops.rs',1742,1742,'st',[('Some(Err(EditError::NoClip))','Some(Err(EditError::NothingUnder))')]),
(C+'tests/ops.rs',2504,2504,'st',[]),
(C+'tests/ops.rs',2931,2931,'st',[('Some(Err(EditError::NoClip))','Some(Err(EditError::NothingUnder))')]),
(C+'tests/ops.rs',3497,3497,'st',[('Some(Err(EditError::NoClip))','Some(Err(EditError::NothingUnder))')]),
(C+'tests/ops.rs',3797,3797,'st',[]),
(C+'tests/ops.rs',3917,3917,'st',[]),
(C+'tests/ops.rs',4432,4432,'st',[]),
(C+'tests/ops.rs',4806,4806,'st',[('Some(Err(EditError::NoClip))','Some(Err(EditError::NothingUnder))')]),
(C+'tests/ops.rs',7261,7261,'st',[('Some(Err(EditError::Reset))','Some(Err(EditError::NothingUnder))')]),
(C+'tests/ops.rs',8450,8450,'au',[('Some(Err(EditError::Attrs))','Some(Err(EditError::NothingUnder))')]),
(C+'tests/ops.rs',8648,8648,'st',[('Err(EditError::NoClip)','Err(EditError::NothingUnder)')]),
(C+'tests/ops.rs',8834,8834,'st',[('Err(EditError::NoClip)','Err(EditError::NothingUnder)')]),
(H,5060,5061,'face.state',[('EditError::NoClip','EditError::NothingUnder')]),
(H,5528,5529,'face.state',[]),
(H,7669,7670,'face.state',[('EditError::NoClip','EditError::NothingUnder')]),
(H,9604,9605,'face.state',[('EditError::NoClip','EditError::NothingUnder')]),
(H,13398,13401,'face.state',[('EditError::NoClip','EditError::NothingUnder')]),
(H,14155,14156,'face.state',[('Some("title-size+: no such clip")','Some(format!("title-size+: {}", EditError::NothingUnder).as_str())')]),
(H,22605,22606,'face.state',[('is_some_and(|e| e.starts_with("reset-attrs: reset-attrs:"))','is_some_and(|e| e == format!("reset-attrs: {}", EditError::NothingUnder))')]),
(H,22857,22858,'face.state',[('is_some_and(|e| e.starts_with("reset-attrs: reset-attrs:"))','is_some_and(|e| e == format!("reset-attrs: {}", EditError::NothingUnder))')]),
(H,25572,25573,'face.state',[('is_some_and(|e| e.starts_with("attrs: attrs:"))','is_some_and(|e| e == format!("attrs: {}", EditError::NothingUnder))')]),
(H,26028,26029,'face.state',[('EditError::NoClip','EditError::NothingUnder')]),
(H,26752,26753,'face.state',[('EditError::NoClip','EditError::NothingUnder')]),
(H,30909,30910,'face.state',[('is_some_and(|e| e.ends_with("no such clip"))','is_some_and(|e| *e == format!("pitch: {}", EditError::NothingUnder))')]),
]
TAG=' // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)'
rev='--reverse' in sys.argv
files={}
for p in PINS: files.setdefault(p[0],[]).append(p)
n=0
for f,ps in files.items():
    L=open(W+f).read().split('\n')
    ps=sorted(ps,key=lambda p:-p[1])
    if rev:
        # the inserted lines shift later pins by 2 each: undo top-down against the shifted lines
        ps=sorted(ps,key=lambda p:p[1]); shift=0
        for _,a,b,v,reps in ps:
            a2=a+shift; ind=L[a2-1][:len(L[a2-1])-len(L[a2-1].lstrip())]
            assert L[a2-1].strip().startswith(f'let ph = {v}.playhead;'),(f,a,L[a2-1][:80])
            assert L[b2-1+2].strip()==f'{v}.playhead = ph;' if (b2:=b+shift) else False,(f,b)
            del L[b2+1]; del L[a2-1]
            for i in range(a2-1,b2):
                for old,new in reps: L[i]=L[i].replace(new,old)
            n+=1
        open(W+f,'w').write('\n'.join(L)); continue
    for _,a,b,v,reps in ps:
        seg=L[a-1:b]; hit=0
        for i in range(a-1,b):
            for old,new in reps:
                if old in L[i]: L[i]=L[i].replace(old,new); hit+=1
        assert hit==len(reps),(f,a,reps,seg)
        ind=L[a-1][:len(L[a-1])-len(L[a-1].lstrip())]
        L.insert(b,ind+f'{v}.playhead = ph;')
        L.insert(a-1,ind+f'let ph = {v}.playhead; {v}.playhead = {v}.timeline.end() + 10;'+TAG)
        n+=1
    open(W+f,'w').write('\n'.join(L))
print('ok', 'reverse' if rev else 'forward', n)
