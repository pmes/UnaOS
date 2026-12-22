//! The word road of the reader, moved whole from lex.rs (VUGSHELL SR1551, a pure move under the file cap): the edge
//! words of a fillet / chamfer and a face word, through brep_core.

use super::*;

// ---- VUGFACEFILLET (SR511): the edge words of a fillet / chamfer; VUGDOCNAMES (SR1339): brep_core's word road ----

/// The edge words of one statement: all index words (today's `Name`s), or the canonical text of every word.
pub(super) enum Words {
    Index(Vec<brep_core::Name>),
    Source(Vec<String>),
}

/// The lexed word `v` as text for brep_core's reader, and each token's byte offset in it with its column on the line;
/// an expression or a string inside a word refuses as before (`BadNumber` / `BadValue`).
fn render(v: &V, key: &str, line: u32, out: &mut String, cols: &mut Vec<(usize, u32)>) -> Result<(), Refusal> {
    match &v.val {
        Val::List(xs) => {
            cols.push((out.len(), v.col));
            out.push('[');
            for (i, x) in xs.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                render(x, key, line, out, cols)?;
            }
            out.push(']');
            Ok(())
        }
        Val::Word(w) => {
            cols.push((out.len(), v.col));
            out.push_str(w);
            Ok(())
        }
        Val::Expr { .. } => Err(Refusal { line, col: v.col, what: What::BadNumber }),
        Val::Str(_) => Err(bad(v, key, line)),
    }
}

/// `[<word> ...]`: a non-empty list of brep_core edge words, each read by `Ref::from_word_with` (THE grammar; an index
/// word `[op role a b]` is `Ref::Name`) with each id word looked up among the entities declared on earlier lines (an id
/// declared earlier that is no entity refuses `WrongTarget`; an id not declared earlier reads as a source that is gone,
/// replay's `SourceGone`); brep_core's named reason maps to `BadNumber` (a bad number) or `BadValue { key }` at the
/// offending token's column.
pub(super) fn edge_words(v: &V, key: &str, line: u32, st: &State) -> Result<Words, Refusal> {
    let xs = list(v, key, line)?;
    if xs.is_empty() {
        return Err(bad(v, key, line));
    }
    let mut names = Vec::new();
    let mut texts = Vec::new();
    let mut index = true;
    for x in xs {
        let (n, text) = one_word(x, key, line, st)?;
        match n {
            Some(n) => names.push(n),
            None => index = false,
        }
        texts.push(text);
    }
    Ok(if index { Words::Index(names) } else { Words::Source(texts) })
}

/// THE read of ONE brep_core word (an edge word of `edges=`, VUGDOCNAMES SR1339; a face word of `face=`, VUGSTUDY
/// SR1370): `Ref::from_word_with` with each id word looked up among the entities declared on earlier lines; returns
/// the index `Name` when the word is the index form, and the canonical bracketed text spelled with the document's ids.
fn one_word(x: &V, key: &str, line: u32, st: &State) -> Result<(Option<brep_core::Name>, String), Refusal> {
    let look = |w: &str| match st.decls.get(w) {
        Some((Kind::Entity, _)) => st.ents.get(w).map(|&i| Look::Entity(i)).unwrap_or(Look::Gone),
        Some(_) => Look::Other,
        None => st.ents.get(w).map(|&i| Look::Entity(i)).unwrap_or(Look::Gone), // VUG-HOLE-FEATURE (SR1560): a hole's `<id>.bore`
    };
    let name = |i: u32| st.ents.iter().find(|(_, k)| **k == i).map(|(n, _)| n.clone());
    list(x, key, line)?;
    let mut text = String::new();
    let mut cols = Vec::new();
    render(x, key, line, &mut text, &mut cols)?;
    let col_of = |at: usize| cols.iter().rev().find(|(o, _)| *o <= at).map(|(_, c)| *c).unwrap_or(x.col);
    match read_word(&text, &look) {
        Ok((brep_core::Ref::Name(n), _)) => Ok((Some(n), alloc::format!("[{}]", n.to_word()))),
        Ok((r, gone)) => Ok((None, spell_word(&r, &gone, &name).ok_or_else(|| bad(x, key, line))?)),
        Err((e, other)) => {
            let col = col_of(e.at);
            let what = match (e.what, other) {
                ("unknown entity", Some(id)) => What::WrongTarget(id),
                ("bad number", _) => What::BadNumber,
                _ => What::BadValue { key: key.to_string() },
            };
            Err(Refusal { line, col, what })
        }
    }
}

/// VUGSTUDY (SR1370): a `face=` value: ONE brep_core word through [`one_word`], its canonical text.
pub(super) fn face_word(v: &V, key: &str, line: u32, st: &State) -> Result<String, Refusal> {
    Ok(one_word(v, key, line, st)?.1)
}
