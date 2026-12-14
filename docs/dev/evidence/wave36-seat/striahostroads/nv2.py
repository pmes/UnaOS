# NV2 (SR1390): 11 Need rows whose NoClip note gains the select sentence; Q3 (EditError::NothingUnder from acting_clip); Q4
import re
R='/home/user/exec/striahostroads/unaos/libs/media/timeline_core/'
ROWS=[("lift","Err(NoClip)"),("split-sel","Err(NoClip)"),("goto-sel","Err(NoClip)"),("move-here","Err(NoClip)"),("duration-","Err(NoClip)"),
("duration+","Err(NoClip)"),("select-label","Err(NoClip)"),("transition-all","Err(NoClip)"),("transition-none","Err(NoClip)"),
("clips-to","Err(NoTrack)"),("select-same-attrs","Err(NoClip)")]
def sub(p,a,b):
    s=open(p).read(); assert s.count(a)==1,(p,a[:60]); open(p,'w').write(s.replace(a,b))
L=R+'src/lib.rs'; s=open(L).read()
n=s.index('pub enum EditError'); end=s.index('\n}\n',n)
s=s[:end]+'\n    /// NOSEL-VERBS-ALL NV2 (LEDGER SR1390, the seat\'s Q3): a kind-3 / track word with nothing selected found no clip under the\n    /// playhead on its target tracks ([`crate::editor::EditorState::acting_clip`]); its note says what to select.\n    NothingUnder,'+s[end:]
open(L,'w').write(s)
sub(L,'            EditError::NoClip => "no such clip",\n','            EditError::NoClip => "no such clip",\n            EditError::NothingUnder => "no such clip; nothing under the playhead (select the clip it acts on)", // NOSEL-VERBS-ALL NV2 (SR1390, Q3)\n')
E=R+'src/editor.rs'
sub(E,'''    /// highest target track's clip under the playhead anyway (switched off, or on a muted track). None: `NoClip`
    /// (`NoTrack` for a track word, its refusal before this rule).''','''    /// highest target track's clip under the playhead anyway (switched off, or on a muted track). None:
    /// `EditError::NothingUnder` (NOSEL-VERBS-ALL NV2, SR1390, the seat's Q3: was `NoClip`, `NoTrack` for a track word), whose
    /// text says what to select.''')
sub(E,'''        let (aim, shown, none) = match kind {
            NoSel::Attr(a) => (a, true, EditError::NoClip),
            NoSel::Track(a) => (a, false, EditError::NoTrack),''','''        let (aim, shown) = match kind {
            NoSel::Attr(a) => (a, true),
            NoSel::Track(a) => (a, false),''')
sub(E,'''                return Ok(p);
            }
        }
        Err(none)
    }''','''                return Ok(p);
            }
        }
        Err(EditError::NothingUnder)
    }''')
sub(E,'        let (pt, pi) = self.selection.ok_or(EditError::Attrs)?;\n        let p = self.selected().ok_or(EditError::Attrs)?.attrs();','        let (pt, pi) = self.selection.ok_or(EditError::NoClip)?; // NOSEL-VERBS-ALL NV2 (SR1390, the seat\'s Q4): nothing selected is the Need refusal (was `Attrs`, a text about attrs-copy)\n        let p = self.selected().ok_or(EditError::Attrs)?.attrs();')
s=open(E).read(); last='    ("nudge", NoSel::Need),\n];\n'; assert s.count(last)==1
blk='    ("nudge", NoSel::Need),\n    // NOSEL-VERBS-ALL NV2 (LEDGER SR1390): Need words whose nothing-selected `NoClip` now says what to select (`refusal_note`);\n    // `clips-to` (its argument form refuses `NoClip`); `select-same-attrs` (Q4: its refusal is `NoClip` now)\n'
for w,_ in ROWS: blk+=f'    ("{w}", NoSel::Need),\n'
open(E,'w').write(s.replace(last,blk+'];\n'))
T=R+'tests/nosel.rs'; s=open(T).read()
last='    ("nudge", "None", false, ""),\n];\n'; assert s.count(last)==1
blk='    ("nudge", "None", false, ""),\n    // NOSEL-VERBS-ALL NV2 (SR1390): measured; the refusal is as before but for select-same-attrs (Q4: was Err(Attrs))\n'
for w,a in ROWS: blk+=f'    ("{w}", "{a}", false, ""),\n'
s=s.replace(last,blk+'];\n')
s=s.replace('assert_eq!(TABLE.len(), 250); // NOSEL-VERBS-ALL NV1 (SR1389): + 39;','assert_eq!(TABLE.len(), 261); // NOSEL-VERBS-ALL NV1 (SR1389): + 39; NV2 (SR1390): + 11;')
m=re.search(r'const NOSEL_VERBS_ALL: \[&str; 39\] = \[\n(.*?)\n\];',s,re.S); words=re.findall(r'"([^"]+)"',m.group(1)); assert len(words)==39
done=[w for w,_ in ROWS]; rest=[w for w in words if w not in done]; assert len(rest)==28,len(rest)
lines=[]; cur='   '
for w in rest:
    piece=f' "{w}",'
    if len(cur)+len(piece)>128: lines.append(cur); cur='   '
    cur+=piece
lines.append(cur)
s=s.replace(m.group(0),'const NOSEL_VERBS_ALL: [&str; 28] = [\n'+'\n'.join(lines)+'\n];')
m=re.search(r'const NOSEL_VERBS_ALL_KINDED: \[&str; 39\] = \[(.*?)\];',s,re.S)
s=s.replace(m.group(0),'const NOSEL_VERBS_ALL_KINDED: [&str; 50] = ['+m.group(1)+', '+', '.join(f'"{w}"' for w in done)+'];')
s+='''
// ---- NOSEL-VERBS-ALL NV2 (LEDGER SR1390): the refusals with nothing selected say what to select (named tail block) ----

/// Q3: a kind-3 and a track word with nothing selected and nothing under the playhead refuse `NothingUnder`, whose note names
/// what to select; Q4: `select-same-attrs` refuses `NoClip`, the Need sentence; a Need word's `NoClip` names what to select.
#[test]
fn nosel_verbs_all_nv2_refusals_say_what_to_select() {
    let mut st = fixture();
    let end = st.timeline.end();
    st.seek(end + 10);
    let tl0 = st.timeline.clone();
    for w in ["opacity-", "gain+", "mute", "track-lock"] {
        assert_eq!(st.verb(w), Some(Err(EditError::NothingUnder)), "{w}");
        assert_eq!(refusal_note(w, &EditError::NothingUnder), format!("{w}: no such clip; nothing under the playhead (select the clip it acts on)"));
    }
    assert_eq!((&st.timeline, st.undo_depth()), (&tl0, 0), "nothing committed");
    let mut st = fixture();
    assert_eq!(st.verb("select-same-attrs"), Some(Err(EditError::NoClip)));
    assert_eq!(refusal_note("select-same-attrs", &EditError::NoClip), "select-same-attrs: no such clip; select the clip it acts on");
    assert_eq!(refusal_note("lift", &EditError::NoClip), "lift: no such clip; select the clip it acts on");
    assert_eq!(refusal_note("clips-to V2", &EditError::NoClip), needs_selection_note("clips-to V2"));
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("select-same-attrs"), Some(Ok(())), "with a selection: as before");
}
'''
open(T,'w').write(s); print('ok')
