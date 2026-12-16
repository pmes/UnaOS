# NV3 (SR1391): the 21 Attr and 5 Track rows (MEASURE: PASS, Q2 Track(Either)); the rows only (the tests follow, measured)
P='/home/user/exec/striahostroads/unaos/libs/media/timeline_core/src/editor.rs'
ROWS=[("gain","Attr(Aim::Audio)"),("fade-in","Attr(Aim::Audio)"),("fade-out","Attr(Aim::Audio)"),("env-curve","Attr(Aim::Audio)"),
("pip","Attr(Aim::Video)"),("pip left","Attr(Aim::Video)"),("pip right","Attr(Aim::Video)"),("pip up","Attr(Aim::Video)"),("pip down","Attr(Aim::Video)"),
("crop","Attr(Aim::Video)"),("scale-","Attr(Aim::Video)"),("scale+","Attr(Aim::Video)"),("title-size-","Attr(Aim::Video)"),("title-size+","Attr(Aim::Video)"),
("title-align","Attr(Aim::Video)"),("title-ink","Attr(Aim::Video)"),("title-style","Attr(Aim::Video)"),("opacity-ease","Attr(Aim::Video)"),
("pitch","Attr(Aim::Either)"),("reset-attrs","Attr(Aim::Either)"),("attrs","Attr(Aim::Either)"),
("track-gain","Track(Aim::Audio)"),("close-gaps","Track(Aim::Either)"),("close-gaps keep","Track(Aim::Either)"),("fill-gaps","Track(Aim::Either)"),("fill-gaps-before","Track(Aim::Either)")]
assert len(ROWS)==26
s=open(P).read(); last='    ("select-same-attrs", NoSel::Need),\n];\n'; assert s.count(last)==1
blk='    ("select-same-attrs", NoSel::Need),\n    // NOSEL-VERBS-ALL NV3 (LEDGER SR1391): kind 3 (the clip under the playhead) and the track words (its track); MEASURE: PASS,\n    // the seat\'s Q2 (the gap words are track words); the note names the clip it acted on (`face::notes::acted_tail`)\n'
for w,k in ROWS: blk+=f'    ("{w}", NoSel::{k}),\n'
open(P,'w').write(s.replace(last,blk+'];\n')); print('ok')
