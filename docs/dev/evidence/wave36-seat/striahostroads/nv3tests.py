# NV3 (SR1391): the measured TABLE rows (throwaway probe at the NV3 tree, deleted), the owed list 28 -> 2, the by-name tests per kind
import re
T='/home/user/exec/striahostroads/unaos/libs/media/timeline_core/tests/nosel.rs'
ROWS=[("gain","Ok",False,"A1 clip 1"),("fade-in","Ok",True,"A1 clip 1"),("fade-out","Ok",True,"A1 clip 1"),("env-curve","Err(Gain)",False,""),
("pip","Ok",True,"V1 clip 1"),("pip left","Err(Xform)",False,""),("pip right","Err(Xform)",False,""),("pip up","Err(Xform)",False,""),("pip down","Err(Xform)",False,""),
("crop","Ok",False,"V1 clip 1"),("scale-","Ok",True,"V1 clip 1"),("scale+","Err(Xform)",False,""),("title-size-","Err(NoSource)",False,""),("title-size+","Err(NoSource)",False,""),
("title-align","Err(NoSource)",False,""),("title-ink","Err(NoSource)",False,""),("title-style","Err(NoSource)",False,""),("opacity-ease","Err(OpacityKey)",False,""),
("pitch","Ok",True,"V1 clip 1"),("reset-attrs","Ok",False,"V1 clip 1"),("attrs","Ok",False,"V1 clip 1"),
("track-gain","Ok",False,"A1 clip 1"),("close-gaps","Ok",True,"V1 clip 1"),("close-gaps keep","Ok",True,"V1 clip 1"),("fill-gaps","Ok",True,"V1 clip 1"),("fill-gaps-before","Err(Negative)",False,"")]
s=open(T).read()
last='    ("select-same-attrs", "Err(NoClip)", false, ""),\n];\n'; assert s.count(last)==1
blk='    ("select-same-attrs", "Err(NoClip)", false, ""),\n    // NOSEL-VERBS-ALL NV3 (SR1391): measured; a refusal is the word\'s own on the lent clip (at playhead 5: V1 / A1 clip 1, no title, full frame)\n'
for w,a,c,on in ROWS: blk+=f'    ("{w}", "{a}", {"true" if c else "false"}, "{on}"),\n'
s=s.replace(last,blk+'];\n')
s=s.replace('assert_eq!(TABLE.len(), 261); // NOSEL-VERBS-ALL NV1 (SR1389): + 39; NV2 (SR1390): + 11;','assert_eq!(TABLE.len(), 287); // NOSEL-VERBS-ALL NV1 (SR1389): + 39; NV2 (SR1390): + 11; NV3 (SR1391): + 26;')
m=re.search(r'const NOSEL_VERBS_ALL: \[&str; 28\] = \[\n(.*?)\n\];',s,re.S); words=re.findall(r'"([^"]+)"',m.group(1)); assert len(words)==28
done=[r[0] for r in ROWS]; rest=[w for w in words if w not in done]; assert rest==["kind","ease"],rest
s=s.replace(m.group(0),'const NOSEL_VERBS_ALL: [&str; 2] = ["kind", "ease"];')
m=re.search(r'const NOSEL_VERBS_ALL_KINDED: \[&str; 50\] = \[(.*?)\];',s,re.S)
s=s.replace(m.group(0),'const NOSEL_VERBS_ALL_KINDED: [&str; 76] = ['+m.group(1)+', '+', '.join(f'"{w}"' for w in done)+'];')
s+='''
// ---- NOSEL-VERBS-ALL NV3 (LEDGER SR1391): kind 3 and the track words with nothing selected, by name (named tail block) ----

/// Kind 3 (audio): `fade-in` with nothing selected runs the fade on THE audio clip under the playhead (A1 clip 1), one undo
/// step, nothing selected after, and the note's tail names the clip; the history entry names it too.
#[test]
fn nosel_verbs_all_nv3_attr_names_the_clip() {
    let mut st = fixture();
    let a1 = track(&st, "A1");
    assert_eq!(st.verb("fade-in"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[a1].clips[0].fade_in, st.undo_depth(), st.selection), (5, 1, None));
    assert_eq!(acted_tail(&st), " on A1 clip 1");
    let mut st = fixture();
    assert_eq!(st.verb("attrs"), Some(Ok(())));
    assert_eq!(st.attrs_show_note().as_deref(), Some("attrs: gain 0.0 dB, fades 0/0, opacity 100%"), "the lent clip's values, nothing selected after");
    assert_eq!((st.selection, st.undo_depth()), (None, 0));
}

/// Kind 3 (video): a title word with nothing selected restyles THE title the picture shows at the playhead.
#[test]
fn nosel_verbs_all_nv3_title_under_the_playhead() {
    let mut st = fixture();
    assert_eq!(st.verb("title"), Some(Ok(())));
    st.deselect();
    let depth = st.undo_depth();
    let tl0 = st.timeline.clone();
    assert_eq!(st.verb("title-size+"), Some(Ok(())), "the title under the playhead");
    let Some(Acted::Clip { at, .. }) = st.acted().cloned() else { panic!("acted on a clip") };
    let title = st.timeline.tracks[at.0].clips[at.1];
    assert!(st.timeline.source(title.src).is_some_and(|s| s.title.is_some()), "a title clip");
    assert_ne!(st.timeline, tl0);
    assert_eq!((st.undo_depth(), st.selection), (depth + 1, None));
}

/// Track words (the seat's Q2): `close-gaps` with nothing selected closes THE track of the clip under the playhead (V1:
/// B moves to 20; V2 and A1 untouched), one step; `fill-gaps` gives one answer on both roads: THE dispatch (`verb`, the
/// UnaOS face) and the walk the host face calls for its count note (`fill_gaps_with`), the same clip named.
#[test]
fn nosel_verbs_all_nv3_track_words() {
    let mut st = fixture();
    let (v1, v2, a1) = (track(&st, "V1"), track(&st, "V2"), track(&st, "A1"));
    let tl0 = st.timeline.clone();
    assert_eq!(st.verb("close-gaps"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[v1].clips[1].at, 20);
    assert_eq!((&st.timeline.tracks[v2], &st.timeline.tracks[a1]), (&tl0.tracks[v2], &tl0.tracks[a1]));
    assert_eq!((acted_tail(&st), st.undo_depth(), st.selection), (" on V1 clip 1".to_string(), 1, None));
    let (mut by_verb, mut by_walk) = (fixture(), fixture());
    assert_eq!(by_verb.verb("fill-gaps"), Some(Ok(())));
    by_walk.arm_word("fill-gaps");
    assert_eq!(by_walk.fill_gaps_with(timeline_core::Edge::Out, false), Ok((1, 0, 0)));
    assert_eq!(by_verb.timeline, by_walk.timeline, "one rule on both roads");
    assert_eq!((acted_tail(&by_verb), acted_tail(&by_walk)), (" on V1 clip 1".to_string(), " on V1 clip 1".to_string()));
}
'''
open(T,'w').write(s); print('ok')
