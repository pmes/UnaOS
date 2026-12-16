# NV2 (SR1390): the seven pins listed to the seat before the commit, old -> new; line-addressed, each old line checked exactly
H='/home/user/exec/striahostroads/handlers/stria/tests/nle.rs'
O='/home/user/exec/striahostroads/unaos/libs/media/timeline_core/tests/ops.rs'
N='/home/user/exec/striahostroads/unaos/libs/media/timeline_core/tests/nosel.rs'
EDITS=[
(H,4431,'    assert_eq!(face.notes.error.take(), Some(format!("speed: {}", EditError::NoClip)), "nothing selected");',
        '    assert_eq!(face.notes.error.take(), Some(format!("speed: {}", EditError::NothingUnder)), "nothing selected"); // NOSEL-VERBS-ALL NV2 (SR1390, Q3): was EditError::NoClip'),
(H,13088,'    assert_eq!(face.notes.error.take(), Some(format!("rspeed: {}", EditError::NoClip)), "nothing selected");',
        '    assert_eq!(face.notes.error.take(), Some(format!("rspeed: {}", EditError::NothingUnder)), "nothing selected"); // NOSEL-VERBS-ALL NV2 (SR1390, Q3): was EditError::NoClip'),
(H,24641,'    assert_eq!(face.notes.error.take(), Some(format!("clips-to V2: {}", EditError::NoClip)));',
        '    assert_eq!(face.notes.error.take(), Some(timeline_core::face::notes::needs_selection_note("clips-to V2"))); // NOSEL-VERBS-ALL NV2 (SR1390): clips-to is Need; was format!("clips-to V2: {}", EditError::NoClip)'),
(H,22028,'    assert_eq!(face.notes.error.take(), Some(format!("move-here: {}", timeline_core::EditError::NoClip)));',
        '    assert_eq!(face.notes.error.take(), Some(timeline_core::face::notes::needs_selection_note("move-here"))); // NOSEL-VERBS-ALL NV2 (SR1390): move-here is Need; was format!("move-here: {}", EditError::NoClip)'),
(H,27871,'    assert_eq!(face.notes.error.take(), Some(format!("select-same-attrs: {}", EditError::Attrs)));',
        '    assert_eq!(face.notes.error.take(), Some(format!("select-same-attrs: {}", EditError::NoClip))); // NOSEL-VERBS-ALL NV2 (SR1390, Q4): was EditError::Attrs (the host\'s attrs words write `{v}: {e}`, not refusal_note: owed HOST-ATTRS-NOTE)'),
(O,9050,'    assert_eq!(st.verb("select-same-attrs"), Some(Err(EditError::Attrs)));',
        '    assert_eq!(st.verb("select-same-attrs"), Some(Err(EditError::NoClip))); // NOSEL-VERBS-ALL NV2 (SR1390, Q4): was Err(EditError::Attrs)'),
(N,502,'                None => assert_eq!(r, Some(Err(if w == "mute" { EditError::NoTrack } else { EditError::NoClip })), "{w} at {ph}"),',
        '                None => assert_eq!(r, Some(Err(EditError::NothingUnder)), "{w} at {ph}"), // NOSEL-VERBS-ALL NV2 (SR1390, Q3): was Err(if mute NoTrack else NoClip)'),
(N,489,'/// and its note says nothing is there to cut. Kind 2 refuses everywhere; a track word in a gap `NoTrack`.',
        '/// and its note says nothing is there to cut. Kind 2 refuses everywhere; kind 3 and a track word in a gap `NothingUnder` (NV2, SR1390).'),
]
import sys
rev='--reverse' in sys.argv
for p,n,old,new in EDITS:
    L=open(p).read().split('\n'); a,b=(new,old) if rev else (old,new)
    assert L[n-1]==a,(p,n,L[n-1][:80]); L[n-1]=b; open(p,'w').write('\n'.join(L))
print('ok', 'reverse' if rev else 'forward')
