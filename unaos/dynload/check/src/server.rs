//! The compiler's side of the `proc_macro` bridge, as small as it can be: token streams are lists,
//! and every span is the same.
use std::ops::{Bound, Range};

use proc_macro::Delimiter;
use proc_macro::bridge::*;

type Tree = TokenTree<Stream, u32, String>;

#[derive(Clone, Default)]
pub struct Stream(pub Vec<Tree>);

pub struct Compiler;

fn show(s: &Stream) -> String {
    let mut out = String::new();
    for t in &s.0 {
        match t {
            TokenTree::Group(g) => {
                let (open, close) = match g.delimiter {
                    Delimiter::Parenthesis => ("(", ") "),
                    Delimiter::Brace => ("{ ", "} "),
                    Delimiter::Bracket => ("[", "] "),
                    Delimiter::None => ("", ""),
                };
                out += open;
                out += g.stream.as_ref().map(show).unwrap_or_default().as_str();
                out += close;
            }
            TokenTree::Punct(p) => {
                out.push(p.ch as char);
                if !p.joint {
                    out.push(' ');
                }
            }
            TokenTree::Ident(i) => out += &format!("{} ", i.sym),
            TokenTree::Literal(l) => {
                let quote = if matches!(l.kind, LitKind::Str) { "\"" } else { "" };
                out += &format!("{quote}{}{quote} ", l.symbol);
            }
        }
    }
    out
}

/// Names, numbers, plain strings, punctuation and groups.
fn read(text: &[u8], at: &mut usize, end: Option<u8>) -> Result<Stream, String> {
    let mut trees = Vec::new();
    let span = 0;
    while let Some(&c) = text.get(*at) {
        let start = *at;
        *at += 1;
        let while_ = |at: &mut usize, f: &dyn Fn(u8) -> bool| {
            while text.get(*at).is_some_and(|&c| f(c)) {
                *at += 1;
            }
        };
        let word = |c: u8| c == b'_' || c.is_ascii_alphanumeric();
        let part = |a: usize, b: usize| String::from_utf8(text[a..b].to_vec()).unwrap();
        trees.push(match c {
            _ if Some(c) == end => return Ok(Stream(trees)),
            _ if c.is_ascii_whitespace() => continue,
            b'(' | b'[' | b'{' => {
                let (delimiter, close) = match c {
                    b'(' => (Delimiter::Parenthesis, b')'),
                    b'[' => (Delimiter::Bracket, b']'),
                    _ => (Delimiter::Brace, b'}'),
                };
                let stream = Some(read(text, at, Some(close))?);
                TokenTree::Group(Group { delimiter, stream, span: DelimSpan::from_single(span) })
            }
            b')' | b']' | b'}' => return Err("a bracket too many".into()),
            b'"' => {
                while_(at, &|c| c != b'"');
                *at += 1;
                let symbol = part(start + 1, *at - 1);
                TokenTree::Literal(Literal { kind: LitKind::Str, symbol, suffix: None, span })
            }
            _ if c.is_ascii_digit() => {
                while_(at, &word);
                let symbol = part(start, *at);
                TokenTree::Literal(Literal { kind: LitKind::Integer, symbol, suffix: None, span })
            }
            _ if word(c) => {
                while_(at, &word);
                TokenTree::Ident(Ident { sym: part(start, *at), kind: IdentKind::Normal, span })
            }
            _ => {
                let joint = text
                    .get(*at)
                    .is_some_and(|c| c.is_ascii_punctuation() && !b"([{\"".contains(c));
                TokenTree::Punct(Punct { ch: c, joint, span })
            }
        });
    }
    if end.is_some() { Err("a bracket is not closed".into()) } else { Ok(Stream(trees)) }
}

pub fn parse(text: &str) -> Result<Stream, String> {
    read(text.as_bytes(), &mut 0, None)
}

impl Stream {
    pub fn text(&self) -> String {
        show(self).split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

#[rustfmt::skip]
impl server::Server for Compiler {
    type TokenStream = Stream;
    type Span = u32;
    type Symbol = String;

    fn globals(&mut self) -> ExpnGlobals<u32> { ExpnGlobals { def_site: 0, call_site: 0, mixed_site: 0 } }
    fn intern_symbol(ident: &str) -> String { ident.into() }
    fn with_symbol_string(symbol: &String, f: impl FnOnce(&str)) { f(symbol) }

    fn track_env_var(&mut self, _: &str, _: Option<&str>) {}
    fn track_path(&mut self, _: &str) {}
    fn literal_from_str(&mut self, s: &str) -> Result<Literal<u32, String>, String> {
        match parse(s)?.0.pop() {
            Some(TokenTree::Literal(l)) => Ok(l),
            _ => Err("not a literal".into()),
        }
    }
    fn emit_diagnostic(&mut self, d: Diagnostic<u32>) { println!("the macro says: {}", d.message) }

    fn ts_drop(&mut self, _: Stream) {}
    fn ts_clone(&mut self, s: &Stream) -> Stream { s.clone() }
    fn ts_is_empty(&mut self, s: &Stream) -> bool { s.0.is_empty() }
    fn ts_expand_expr(&mut self, _: &Stream) -> Result<Stream, ()> { Err(()) }
    fn ts_from_str(&mut self, s: &str) -> Result<Stream, String> { parse(s) }
    fn ts_to_string(&mut self, s: &Stream) -> String { s.text() }
    fn ts_from_token_tree(&mut self, t: Tree) -> Stream { Stream(vec![t]) }
    fn ts_concat_trees(&mut self, base: Option<Stream>, trees: Vec<Tree>) -> Stream {
        let mut s = base.unwrap_or_default();
        s.0.extend(trees);
        s
    }
    fn ts_concat_streams(&mut self, base: Option<Stream>, streams: Vec<Stream>) -> Stream {
        let mut s = base.unwrap_or_default();
        streams.into_iter().for_each(|t| s.0.extend(t.0));
        s
    }
    fn ts_into_trees(&mut self, s: Stream) -> Vec<Tree> { s.0 }

    fn span_debug(&mut self, s: u32) -> String { s.to_string() }
    fn span_parent(&mut self, _: u32) -> Option<u32> { None }
    fn span_source(&mut self, s: u32) -> u32 { s }
    fn span_byte_range(&mut self, _: u32) -> Range<usize> { 0..0 }
    fn span_start(&mut self, s: u32) -> u32 { s }
    fn span_end(&mut self, s: u32) -> u32 { s }
    fn span_line(&mut self, _: u32) -> usize { 1 }
    fn span_column(&mut self, _: u32) -> usize { 1 }
    fn span_file(&mut self, _: u32) -> String { String::new() }
    fn span_local_file(&mut self, _: u32) -> Option<String> { None }
    fn span_join(&mut self, s: u32, _: u32) -> Option<u32> { Some(s) }
    fn span_subspan(&mut self, s: u32, _: Bound<usize>, _: Bound<usize>) -> Option<u32> { Some(s) }
    fn span_resolved_at(&mut self, s: u32, _: u32) -> u32 { s }
    fn span_source_text(&mut self, _: u32) -> Option<String> { None }
    fn span_save_span(&mut self, _: u32) -> usize { 0 }
    fn span_recover_proc_macro_span(&mut self, _: usize) -> u32 { 0 }

    fn symbol_normalize_and_validate_ident(&mut self, s: &str) -> Result<String, ()> { Ok(s.into()) }
}
