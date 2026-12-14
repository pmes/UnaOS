# NV4 (SR1392): kind and ease are Transition words (SR1356's acting_cut); the owed list is gone: every Editor row has a NOSEL row
import re
E='/home/user/exec/striahostroads/unaos/libs/media/timeline_core/src/editor.rs'
T='/home/user/exec/striahostroads/unaos/libs/media/timeline_core/tests/nosel.rs'
def sub(s,a,b):
    assert s.count(a)==1,a[:80]; return s.replace(a,b)
s=open(E).read()
s=sub(s,'    ("close-gaps keep sync", NoSel::Same(Why::WholeTimeline)),\n];\n','''    ("close-gaps keep sync", NoSel::Same(Why::WholeTimeline)),
    // NOSEL-VERBS-ALL NV4 (LEDGER SR1392): the transition's type and ease with nothing selected: the transition at the edit at or
    // nearest the playhead (SR1356's `acting_cut`, the earlier on a tie), its note naming the cut; none in reach: as before
    ("kind", NoSel::Transition),
    ("ease", NoSel::Transition),
];
''')
s=sub(s,'''/// STRIANOSEL: THE word -> kind table, one row per `Answer::Editor` word of `crate::keys` ROWS and per edit word STRIAHOSTROADS
/// moved into THE dispatch (NOSEL-VERBS, SR1356); every other Editor word is on the owed list NOSEL-VERBS-ALL (tests/nosel.rs
/// holds both exactly).''','''/// STRIANOSEL: THE word -> kind table, one row per `face::words` Editor word (NOSEL-VERBS-ALL, SR1389-SR1392: every Editor word
/// has its row, tests/nosel.rs `strianosel_every_editor_word_has_a_row`) and the whole-timeline argument forms under a track
/// word's head.''')
open(E,'w').write(s)
s=open(T).read()
s=sub(s,'    ("close-gaps keep sync", "Ok", true, ""),\n];\n','''    ("close-gaps keep sync", "Ok", true, ""),
    ("kind", "Err(Transition)", false, ""), // NOSEL-VERBS-ALL NV4 (SR1392): the fixture has no transition in reach: as before
    ("ease", "Err(Transition)", false, ""),
];
''')
s=s.replace('assert_eq!(TABLE.len(), 290); //','assert_eq!(TABLE.len(), 292); //').replace('the 3 whole-timeline forms (NOSEL_FORMS);','the 3 whole-timeline forms (NOSEL_FORMS); NV4 (SR1392): + kind, ease;')
m=re.search(r'\n/// NOSEL-VERBS-ALL \(owed, the next arc.*?\nconst NOSEL_VERBS_ALL: \[&str; 2\] = \["kind", "ease"\];\n',s,re.S); assert m,'owed const'
s=s.replace(m.group(0),'\n')
m=re.search(r'const NOSEL_VERBS_ALL_KINDED: \[&str; 76\] = \[(.*?)\];',s,re.S)
s=s.replace(m.group(0),'const NOSEL_VERBS_ALL_KINDED: [&str; 78] = ['+m.group(1)+', "kind", "ease"];')
m=re.search(r'/// Every Editor word of the face\'s word table has a NOSEL kind or is on the owed list.*?\nfn striahostroads_nosel_verbs_all_is_exact\(\) \{.*?\n\}\n',s,re.S); assert m,'exact test'
s=s.replace(m.group(0),'''/// NOSEL-VERBS-ALL (SR1389-SR1392): every Editor word of the face's word table has its NOSEL row (R136: each word has ONE
/// nothing-selected kind); a new Editor word without one goes red here. (Was `striahostroads_nosel_verbs_all_is_exact`, which
/// held the owed list NOSEL_VERBS_ALL exactly: 78 words at SR1356, empty at SR1392, so the list is gone.)
#[test]
fn strianosel_every_editor_word_has_a_row() {
    let editor: Vec<&str> = face::WORDS.iter().filter(|r| r.1 == face::Class::Editor).map(|r| r.0).collect();
    assert_eq!(editor.len(), 289);
    let no_kind: Vec<&str> = editor.iter().copied().filter(|w| !NOSEL.iter().any(|r| r.0 == *w)).collect();
    assert_eq!(no_kind, Vec::<&str>::new(), "every Editor word has its NOSEL row");
    for w in NOSEL_VERBS {
        assert!(editor.contains(&w) && NOSEL.iter().any(|r| r.0 == w), "{w}: an Editor word with its kind");
    }
}
''')
s+='''
// ---- NOSEL-VERBS-ALL NV4 (LEDGER SR1392): kind and ease on the transition at the nearest cut (named tail block) ----

/// `kind` / `ease` with nothing selected change THE transition at the edit nearest the playhead (SR1356's rule: on `butted()`
/// from 12 the V1 cut at 10 carries the dissolve), one undo step each, nothing selected after, the note naming the cut; with no
/// transition in reach they refuse as before.
#[test]
fn nosel_verbs_all_nv4_kind_and_ease() {
    let mut st = butted();
    st.timeline = st.timeline.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 4).unwrap();
    st.seek(12);
    let x0 = st.timeline.tracks[0].transitions[0];
    assert_eq!(st.verb("kind"), Some(Ok(())));
    let x1 = st.timeline.tracks[0].transitions[0];
    assert_ne!(x1.kind, x0.kind, "the type steps");
    assert_eq!((st.selection, st.transition, st.undo_depth()), (None, None, 1), "nothing selected after, one step");
    assert_eq!(acted_tail(&st), " on V1 cut at 00:00:00:10");
    assert_eq!(st.verb("ease"), Some(Ok(())));
    assert_ne!(st.timeline.tracks[0].transitions[0].ease, x1.ease, "the ease steps");
    assert_eq!((st.selection, st.transition, st.undo_depth()), (None, None, 2));
    assert_eq!(acted_tail(&st), " on V1 cut at 00:00:00:10");
    let mut none = butted();
    none.seek(12);
    assert_eq!((none.verb("kind"), none.verb("ease")), (Some(Err(EditError::Transition)), Some(Err(EditError::Transition))), "no transition in reach: as before");
}
'''
open(T,'w').write(s); print('ok')
