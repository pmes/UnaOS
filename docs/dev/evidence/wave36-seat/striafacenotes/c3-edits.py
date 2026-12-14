# STRIAFACENOTES commit 3 (SR1321): the host adapters' text replaced by timeline_core::face::notes calls. Each edit is an
# exact substring that must occur the stated number of times.
import re
p='handlers/stria/src/nle_face.rs'; s=open(p).read()
N='timeline_core::face::notes::'
R='timeline_core::editor::refusal_note'
def rep(old,new,count=1):
    global s
    c=s.count(old); assert c==count, (c,old[:120]); s=s.replace(old,new)
SG='let s = |n: usize| if n == 1 { "" } else { "s" };\n                    '
# gaps: the three removed-fades lines
for word,lit in [('v','{v}'),('"close-gaps all"','close-gaps all'),('"close-gaps sync"','close-gaps sync')]:
    rep(f'if gone > 0 {{\n                    {SG}self.notes.set(Some(format!("{lit}: closed {{gaps}} gap{{}}, removed {{gone}} fade{{}}", s(gaps), s(gone)))); // STRIAGAPSTHREE (SR9028): a success line is a note\n                }}',
        f'if let Some(n) = {N}close_gaps_note({word}, gaps, gone) {{\n                    self.notes.set(Some(n)); // STRIAGAPSTHREE (SR9028): a success line is a note; STRIAFACENOTES (SR1321): timeline_core::face\'s text\n                }}')
rep('Some(Err(e)) => self.notes.error = Some(format!("{v}: {e}")),\n            Some(Ok(())) => {\n                let gone = fades.saturating_sub(count(&self.state.timeline, track));',
    f'Some(Err(e)) => self.notes.error = Some({R}(v, &e)),\n            Some(Ok(())) => {{\n                let gone = fades.saturating_sub(count(&self.state.timeline, track));')
rep('''            Some(Err(e)) => {
                let tl = &self.state.timeline;
                let name = match tl.close_gaps_all() {
                    Err((t, _)) => {
                        let kind = tl.tracks[t].kind;
                        let n = tl.tracks[..=t].iter().filter(|k| k.kind == kind).count();
                        format!("{}{n}: ", if kind == Kind::Video { 'V' } else { 'A' })
                    }
                    Ok(_) => String::new(),
                };
                self.notes.error = Some(format!("close-gaps all: {name}{e}"));
            }''', f'            Some(Err(e)) => self.notes.error = Some({N}close_gaps_all_refusal(&self.state.timeline, &e)), // STRIAFACENOTES (SR1321): timeline_core::face\'s text')
rep('Some(Err(e)) => self.notes.error = Some(format!("close-gaps sync: {e}")),', f'Some(Err(e)) => self.notes.error = Some({R}("close-gaps sync", &e)),')
rep('''                if kept > 0 {
                    let closed = before.saturating_sub(kept);
                    self.notes.set(Some(format!("close-gaps keep: closed {closed} gap{}, kept {kept}", if closed == 1 { "" } else { "s" })));
                }''', f'''                if let Some(n) = {N}close_gaps_keep_note(before.saturating_sub(kept), kept) {{
                    self.notes.set(Some(n)); // STRIAFACENOTES (SR1321): timeline_core::face's text
                }}''')
rep('Some(Err(e)) => self.notes.error = Some(format!("close-gaps keep: {e}")),', f'Some(Err(e)) => self.notes.error = Some({R}("close-gaps keep", &e)),')
rep('self.notes.error = Some(format!("close-gaps keep: say {GAPS_KEEP_FORMS}"));', f'self.notes.error = Some({N}close_gaps_keep_forms_refusal());')
rep('''            Some(Err(e)) => {
                let tl = &self.state.timeline;
                let name = match (sync, tl.close_gaps_keep_all()) {
                    (false, Err((t, _))) => tl.track_name(t).map_or(String::new(), |n| format!("{n}: ")),
                    _ => String::new(),
                };
                self.notes.error = Some(format!("{word}: {name}{e}"));
            }''', f'            Some(Err(e)) => self.notes.error = Some({N}close_gaps_keep_all_refusal(&self.state.timeline, sync, word, &e)), // STRIAFACENOTES (SR1321): timeline_core::face\'s text')
rep('''                if kept > 0 {
                    let s = |n: usize| if n == 1 { "" } else { "s" };
                    let closed = before.saturating_sub(kept);
                    self.notes.set(Some(format!("{word}: closed {closed} gap{}, kept {kept} gap{}", s(closed), s(kept))));
                }''', f'''                if let Some(n) = {N}close_gaps_keep_all_note(word, before.saturating_sub(kept), kept) {{
                    self.notes.set(Some(n)); // STRIAFACENOTES (SR1321): timeline_core::face's text
                }}''')
# mark-span
rep('''            Ok(()) => {
                let tl = &self.state.timeline;
                let (a, b) = tl.marks;
                let (a, b) = (a.map_or_else(String::new, |t| span_tc(tl, t)), b.map_or_else(String::new, |t| span_tc(tl, t)));
                self.notes.error = None;
                self.notes.set(Some(format!("{v}: {a} .. {b}")));
            }
            Err(e) => self.notes.error = Some(format!("{v}: {e}")),''', f'''            Ok(()) => {{
                self.notes.error = None;
                self.notes.set(Some({N}mark_span_note(&self.state.timeline, v))); // STRIAFACENOTES (SR1321): timeline_core::face's text
            }}
            Err(e) => self.notes.error = Some({R}(v, &e)),''')
open(p,'w').write(s); print('c3 edits part 1 ok')
