# NV1 (SR1389): the 29 Same rows and the 10 Need rows whose refusal text cannot move; measured values from nosel-verbs-all.md
import re,sys
R='/home/user/exec/striahostroads/unaos/libs/media/timeline_core/'
ROWS=[ # (word, kind, measured answer, changed)
("paste-over","Same(Why::Source)","Err(NoClip)",False),("insert-all","Same(Why::Source)","Err(NoClip)",False),
("insert-marked-all","Same(Why::Marks)","Err(NoMarks(Both))",False),("gap-select","Same(Why::Marks)","Ok",True),
("in--","Same(Why::Marks)","Err(MarkUnset)",False),("in++","Same(Why::Marks)","Err(MarkUnset)",False),
("out--","Same(Why::Marks)","Err(MarkUnset)",False),("out++","Same(Why::Marks)","Err(MarkUnset)",False),
("marker colour","Same(Why::Markers)","Err(Marker)",False),("marker range","Same(Why::Markers)","Err(Marker)",False),
("marker marks","Same(Why::Markers)","Err(Marker)",False),("marker-at-marks","Same(Why::Markers)","Err(Marks)",False),
("marker-clear-marks","Same(Why::Markers)","Err(NoMarks(Both))",False),("marker-every","Same(Why::Markers)","Err(Marker)",False),
("marker-keep-marks","Same(Why::Markers)","Err(NoMarks(Both))",False),("marker-snap","Same(Why::Markers)","Err(Marker)",False),
("marker-renumber","Same(Why::Markers)","Err(Marker)",False),("marker-trim-marks","Same(Why::Markers)","Err(NoMarks(Both))",False),
("through","Same(Why::Select)","Ok",False),("select-here","Same(Why::Select)","Ok",False),("select-video","Same(Why::Select)","Ok",False),
("select-audio","Same(Why::Select)","Ok",False),("select-short","Same(Why::Select)","Err(ShortLength)",False),
("select-gaps-short","Same(Why::Select)","Err(ShortLength)",False),
("track+ audio","Same(Why::WholeTimeline)","Ok",True),("freeze-all","Same(Why::WholeTimeline)","Ok",True),
("snapshots","Same(Why::WholeTimeline)","Ok",False),("snapshot-drop","Same(Why::WholeTimeline)","Err(Snapshot)",False),
("playhead-snap","Same(Why::Navigation)","Ok",False),
("match-attrs","Need","Err(Match)",False),("track-clear","Need","Err(TrackClear)",False),("track-clear-after","Need","Err(TrackClear)",False),
("track-clear-before","Need","Err(TrackClear)",False),("track-clear-marks","Need","Err(NoMarks(Both))",False),
("track-cut-marks","Need","Err(NoMarks(Both))",False),("rtrim","Need","None",False),("slip","Need","None",False),
("slide","Need","None",False),("nudge","Need","None",False),
]
assert len(ROWS)==39
e=R+'src/editor.rs'; s=open(e).read()
anchor='    ("freeze", NoSel::Same(Why::WholeTimeline)),\n];\n'
assert s.count(anchor)==1
block='    ("freeze", NoSel::Same(Why::WholeTimeline)),\n    // NOSEL-VERBS-ALL NV1 (LEDGER SR1389): the owed Editor words whose kind moves nothing: Same (no selection involved) and the\n    // Need words whose refusal is not `NoClip` (it already says what is missing); MEASURE: PASS, Q1 (the track-clear words: Need)\n'
for w,k,_,_ in ROWS: block+=f'    ("{w}", NoSel::{k}),\n'
s=s.replace(anchor,block+'];\n'); open(e,'w').write(s)
t=R+'tests/nosel.rs'; s=open(t).read()
a2='    ("freeze", "Ok", true, ""),\n];\n'; assert s.count(a2)==1
b2='    ("freeze", "Ok", true, ""),\n    // NOSEL-VERBS-ALL NV1 (SR1389): measured at 58b35539e (nosel-verbs-all.md); no behaviour moves\n'
for w,_,a,c in ROWS: b2+=f'    ("{w}", "{a}", {"true" if c else "false"}, ""),\n'
s=s.replace(a2,b2+'];\n')
s=s.replace('assert_eq!(TABLE.len(), 211); //','assert_eq!(TABLE.len(), 250); // NOSEL-VERBS-ALL NV1 (SR1389): + 39;')
m=re.search(r'const NOSEL_VERBS_ALL: \[&str; 78\] = \[\n(.*?)\n\];',s,re.S); assert m
words=re.findall(r'"([^"]+)"',m.group(1)); assert len(words)==78
done=[w for w,_,_,_ in ROWS]; rest=[w for w in words if w not in done]; assert len(rest)==39
lines=[]; cur='   '
for w in rest:
    piece=f' "{w}",'
    if len(cur)+len(piece)>128: lines.append(cur); cur='   '
    cur+=piece
lines.append(cur)
s=s.replace(m.group(0),'const NOSEL_VERBS_ALL: [&str; 39] = [\n'+'\n'.join(lines)+'\n];\n\n/// NOSEL-VERBS-ALL (SR1389 onward): the owed words given their kind in this arc, in the order they were given it; the drift\n/// gate reads them beside keys ROWS and NOSEL_VERBS.\nconst NOSEL_VERBS_ALL_KINDED: [&str; 39] = ['+', '.join(f'"{w}"' for w in done)+'];')
old='    words.extend(NOSEL_VERBS); // STRIAHOSTROADS T (SR1356): NOSEL-VERBS, the arc\'s edit words (ruling A)\n'
assert s.count(old)==1
s=s.replace(old,old+'    words.extend(NOSEL_VERBS_ALL_KINDED); // NOSEL-VERBS-ALL (SR1389 onward)\n')
open(t,'w').write(s)
print('ok')
