//! The tokens of the reader, moved whole from lex.rs (SR2025, a pure move under the file cap).
//! One line to its verb, its id and its `key=value` items: the byte cursor, the one escaping rule, comments.

use super::*;

/// A lexed value and the column it starts at.
#[derive(Clone, Debug)]
pub(super) struct V {
    pub(super) val: Val,
    pub(super) col: u32,
}

#[derive(Clone, Debug)]
pub(super) enum Val {
    Str(String),
    Word(String),
    List(Vec<V>),
    /// VUGDOCPARAM (SR1334): `(<expr>)` — the text between the parentheses (its first byte at the value's column + 1)
    /// and, once the statement's pre-pass evaluated it, its value (the header and `param` take it otherwise).
    Expr { src: String, value: Option<f64> },
}

pub(super) struct Item {
    pub(super) key: String,
    pub(super) kcol: u32,
    pub(super) v: V,
}

pub(super) struct Toks {
    pub(super) verb: String,
    pub(super) vcol: u32,
    pub(super) id: Option<(String, u32)>,
    pub(super) items: Vec<Item>,
}

/// A word ends at white space or one of these.
pub(super) fn is_stop(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'"' | b'[' | b']' | b'#' | b'=')
}

pub(super) fn valid_verb(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty() && b[0].is_ascii_lowercase() && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_' || *c == b'-')
}

pub(super) fn valid_key(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty() && b[0].is_ascii_lowercase() && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
}

pub(super) fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

pub(super) struct Cur<'a> {
    pub(super) s: &'a str,
    pub(super) pos: usize,
    pub(super) line: u32,
}

impl<'a> Cur<'a> {
    pub(super) fn peek(&self) -> Option<u8> {
        self.s.as_bytes().get(self.pos).copied()
    }
    pub(super) fn col(&self) -> u32 {
        self.pos as u32 + 1
    }
    pub(super) fn at(&self, col: u32, what: What) -> Refusal {
        Refusal { line: self.line, col, what }
    }
    pub(super) fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ') | Some(b'\t')) {
            self.pos += 1;
        }
    }
    /// The end of the statement: the end of the line or a comment.
    pub(super) fn at_end(&self) -> bool {
        matches!(self.peek(), None | Some(b'#'))
    }
    pub(super) fn word(&mut self) -> &'a str {
        let st = self.pos;
        while let Some(b) = self.peek() {
            if is_stop(b) {
                break;
            }
            self.pos += 1;
        }
        &self.s[st..self.pos]
    }
    /// A string, the cursor on its opening quote: the ONE escaping rule.
    pub(super) fn string(&mut self) -> Result<String, Refusal> {
        let open = self.col();
        self.pos += 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.s[self.pos..].chars().next() else {
                return Err(self.at(open, What::Unterminated));
            };
            match c {
                '"' => {
                    self.pos += 1;
                    return Ok(out);
                }
                '\\' => {
                    let ecol = self.col();
                    self.pos += 1;
                    let Some(e) = self.peek() else {
                        return Err(self.at(open, What::Unterminated));
                    };
                    self.pos += 1;
                    match e {
                        b'\\' => out.push('\\'),
                        b'"' => out.push('"'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            if self.peek() != Some(b'{') {
                                return Err(self.at(ecol, What::BadEscape));
                            }
                            self.pos += 1;
                            let st = self.pos;
                            while matches!(self.peek(), Some(h) if h.is_ascii_hexdigit()) {
                                self.pos += 1;
                            }
                            let hex = &self.s[st..self.pos];
                            if hex.is_empty() || hex.len() > 6 || self.peek() != Some(b'}') {
                                return Err(self.at(ecol, What::BadEscape));
                            }
                            self.pos += 1;
                            let ch = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32);
                            match ch {
                                Some(ch) => out.push(ch),
                                None => return Err(self.at(ecol, What::BadEscape)),
                            }
                        }
                        _ => return Err(self.at(ecol, What::BadEscape)),
                    }
                }
                c => {
                    out.push(c);
                    self.pos += c.len_utf8();
                }
            }
        }
    }
    /// A value for `key`: a string, a list or a word.
    pub(super) fn value(&mut self, key: &str) -> Result<V, Refusal> {
        let col = self.col();
        match self.peek() {
            Some(b'"') => Ok(V { val: Val::Str(self.string()?), col }),
            // VUGDOCPARAM (SR1334): `(` opens an expression that runs to its matching `)` on this line.
            Some(b'(') => {
                let b = self.s.as_bytes();
                let mut depth = 0u32;
                let mut close = None;
                for (i, &c) in b.iter().enumerate().skip(self.pos) {
                    match c {
                        b'(' => depth += 1,
                        b')' => {
                            depth -= 1;
                            if depth == 0 {
                                close = Some(i);
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                let Some(close) = close else { return Err(self.at(col, What::Unterminated)) };
                let src = self.s[self.pos + 1..close].to_string();
                self.pos = close + 1;
                Ok(V { val: Val::Expr { src, value: None }, col })
            }
            Some(b'[') => {
                self.pos += 1;
                let mut items = Vec::new();
                loop {
                    self.ws();
                    match self.peek() {
                        None | Some(b'#') => return Err(self.at(col, What::Unterminated)),
                        Some(b']') => {
                            self.pos += 1;
                            return Ok(V { val: Val::List(items), col });
                        }
                        _ => items.push(self.value(key)?),
                    }
                }
            }
            _ => {
                let w = self.word();
                if w.is_empty() {
                    return Err(self.at(col, What::BadValue { key: key.to_string() }));
                }
                Ok(V { val: Val::Word(w.to_string()), col })
            }
        }
    }
}

/// One line to its tokens, or None for a blank / comment-only line.
pub(super) fn lex_line(s: &str, line: u32) -> Result<Option<Toks>, Refusal> {
    let mut c = Cur { s, pos: 0, line };
    c.ws();
    if c.at_end() {
        return Ok(None);
    }
    let vcol = c.col();
    let verb = c.word();
    if !valid_verb(verb) {
        return Err(c.at(vcol, What::BadVerb));
    }
    let mut t = Toks { verb: verb.to_string(), vcol, id: None, items: Vec::new() };
    loop {
        let before = c.pos;
        c.ws();
        if c.at_end() {
            break;
        }
        if c.pos == before {
            return Err(c.at(c.col(), What::Trailing));
        }
        let hcol = c.col();
        let head = c.word();
        if c.peek() == Some(b'=') {
            if !valid_key(head) {
                return Err(c.at(hcol, What::Trailing));
            }
            c.pos += 1;
            if t.items.iter().any(|i| i.key == head) {
                return Err(c.at(hcol, What::DuplicateKey(head.to_string())));
            }
            let v = c.value(head)?;
            t.items.push(Item { key: head.to_string(), kcol: hcol, v });
        } else {
            if head.is_empty() || t.id.is_some() || !t.items.is_empty() {
                return Err(c.at(hcol, What::Trailing));
            }
            if !valid_id(head) {
                return Err(c.at(hcol, What::BadId));
            }
            t.id = Some((head.to_string(), hcol));
        }
    }
    Ok(Some(t))
}
