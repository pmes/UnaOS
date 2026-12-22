//! The machine library half of the reader, moved whole from lex.rs (VUGCUT SR1560, a pure move under the file cap).

use super::*;

// ---- VUGMAKEMACHINELIB (SR544): a machine from a library ----

/// The resolver that holds nothing: [`read`]'s, and a library's own (a library naming a library refuses).
pub(super) struct NoLib;

impl Lib for NoLib {
    fn resolve(&self, _name: &str) -> Option<String> {
        None
    }
}

/// The `lib=<name>` value resolved and read by THE reader: the library machine's statement with its axes / tools held
/// in `lib` (the caller sets the part's id and `loaded`). The name is a word of the id charset (never a path); an
/// unresolved name is `UnknownLib`, a library that does not read or holds more than the machine is `BadLib`, both at
/// the part's line and the value's column.
pub(super) fn lib_machine(lv: &V, line: u32, lib: &dyn Lib) -> Result<MachineStmt, Refusal> {
    let name = match &lv.val {
        Val::Word(w) if valid_id(w) => w.clone(),
        _ => return Err(bad(lv, "lib", line)),
    };
    let Some(text) = lib.resolve(&name) else {
        return Err(Refusal { line, col: lv.col, what: What::UnknownLib(name) });
    };
    let at = |r: Refusal| Refusal { line, col: lv.col, what: What::BadLib { name: name.clone(), at: Box::new(r) } };
    let not = |l: u32| at(Refusal { line: l, col: 1, what: What::NotLibrary });
    let d = read_with(&text, &NoLib).map_err(|r| at(r))?;
    let m = match d.stmts.first() {
        Some(Stmt::Machine(m)) if m.loaded.is_none() => m.clone(),
        Some(_) => return Err(not(d.line(0))),
        None => return Err(not(1)),
    };
    let mut stmts = Vec::new();
    for (i, s) in d.stmts.iter().enumerate().skip(1) {
        match s {
            Stmt::Axis(_) | Stmt::Tool(_) => stmts.push(s.clone()),
            _ => return Err(not(d.line(i))),
        }
    }
    Ok(MachineStmt { lib: Some(MachineLib { name, stmts }), ..m })
}

// ---- VUGMAKEMACHINELIBHELD (SR556): a re-read from the libraries the Doc holds ----

/// The resolver that answers from a document's own held libraries: `lib=<name>` resolves to the library the Doc's
/// machine already carries (`MachineStmt.lib`), written by THE writer as a library document (the machine without
/// `loaded`, then its axes / tools) and read back by THE reader in [`lib_machine`]; no file is opened (BP-vug-4).
/// A name the Doc does not hold resolves None (`UnknownLib` by line).
pub struct HeldLib<'a>(pub &'a Doc);

impl Lib for HeldLib<'_> {
    fn resolve(&self, name: &str) -> Option<String> {
        self.0.stmts.iter().find_map(|s| match s {
            Stmt::Machine(m) => m.lib.as_ref().filter(|l| l.name == name).map(|l| {
                let mut stmts = Vec::with_capacity(l.stmts.len() + 1);
                stmts.push(Stmt::Machine(MachineStmt { loaded: None, lib: None, ..m.clone() }));
                stmts.extend(l.stmts.iter().cloned());
                crate::write::write(&Doc { tol: self.0.tol, stmts, lines: Vec::new() })
            }),
            _ => None,
        })
    }
}

impl Doc {
    /// THE reader over `text` resolving `machine <id> lib=<name>` from the libraries this Doc holds ([`HeldLib`]): a
    /// re-read of the document's own text (an applied proposal, a deleted row) needs no filesystem and survives a
    /// Save As to another directory.
    pub fn reread(&self, text: &str) -> Result<Doc, Refusal> {
        read_with(text, &HeldLib(self))
    }
}
