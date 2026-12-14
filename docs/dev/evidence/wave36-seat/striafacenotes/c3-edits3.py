p='handlers/stria/src/nle_face.rs'; s=open(p).read()
def rep(old,new,count=1):
    global s
    c=s.count(old); assert c==count, (c,old[:120]); s=s.replace(old,new)
rep('''        match r {
            Ok(t) => {
                self.notes.error = None;
                self.notes.set(Some(format!("{word}: {}", self.tick_words(t))));
            }
            Err(e) => self.notes.error = Some(format!("{word}: {e}")),
        }''', '''        match timeline_core::face::notes::goto_said(&self.state.timeline, word, r) { // STRIAFACENOTES (SR1321): timeline_core::face's text
            Said::Note(n) => {
                self.notes.error = None;
                self.notes.set(Some(n));
            }
            Said::Error(e) => self.notes.error = Some(e),
        }''')
rep('self.tick_words(t)', 'tick_words(&self.state.timeline, t)')
rep('Some(goto_note(v, self.stat', 'Some(goto_mark_note(v, self.stat')
open(p,'w').write(s); print('c3 edits part 3 ok')
s=open(p).read()
old='''/// STRIAMARKSGOTO: `<word>: <tc>` for the playhead `ph`; when the word's mark is not the playhead (the seek clamped it to
/// the programme end) the note names the mark.
fn goto_note(v: &str, marks: (Option<i64>, Option<i64>), ph: i64, fps: Option<u32>) -> String {
    let m = if v == "goto-in" { marks.0 } else { marks.1 };
    match m {
        Some(t) if t != ph => format!("{v}: {} (the mark {} is past the programme end)", mark_text(Some(ph), fps), mark_text(m, fps)),
        _ => format!("{v}: {}", mark_text(Some(ph), fps)),
    }
}
'''
assert s.count(old)==1; s=s.replace(old,''); open(p,'w').write(s); print('free goto_note removed')
