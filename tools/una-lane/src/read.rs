// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The reader: `linuxabi/*.rs` and `hand.tsv` in, a [`Table`] out. It stops on what it does not understand, and names every
//! such place at once.

use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use syn::spanned::Spanned;
use syn::visit::{self, Visit};

/// Every shape the supervisor has. A hand line may name one of these, `linux`, or `absent`.
pub const SHAPES: &[&str] = &[
    "access", "arch_prctl", "chmod", "clock", "clone", "execve", "fallocate", "fsync", "msync", "fcntl", "fdzero", "ftruncate", "futex", "getcpu", "getdents",
    "getrandom", "ioctl", "iov", "kill", "lseek", "madvise", "mkdir", "mmap", "mprotect", "notsock", "open", "path", "poll", "prctl",
    "read", "readlink", "rename", "rlimit", "sigmask", "sigreturn", "sleep", "socketpair", "stat", "stat+fdtime", "sysinfo", "times",
    "uname", "unlink", "wait4", "waitid", "write", "zeros", "affinity",
    // the bench's copy (hand-bench.tsv): existence before permission, files by identity, times and dates kept
    "stat+kept", "open+place", "mkdir+seen", "unlink+seen", "rename+over", "chmod+rw", "chown", "clock+wall", "rlimit+fixed", "link",
    "utimens", "statfs",
    // and at e565e58a3: the execute bit counts, a script runs, a flush is asked, only a terminal has a size, an open file is replaced
    "access+mode", "execve+mode", "fsync+flush", "ioctl+con", "rename+open",
];

/// Calls whose arms are read a level deeper: (nr, function holding the inner `match`, its scrutinee; `None` = the arm itself).
const SWITCHES: &[(u32, Option<&str>, &str)] =
    &[(72, Some("do_fcntl"), "cmd"), (157, None, "a [0]"), (158, None, "a [0]"), (202, Some("futex"), "op")];

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// The layer answers this constant.
    Const(i64),
    /// The same as Linux: let through.
    Linux,
    Shape(String),
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub kind: Kind,
    pub cite: String,
    /// `-` (no difference to state), `read`, or `inferred`.
    pub basis: String,
    pub note: String,
}

#[derive(Clone, Debug)]
pub struct HandRow {
    pub keys: String,
    pub kind: String,
    pub cite: String,
    pub func: String,
    pub print: String,
    pub basis: String,
    pub note: String,
}

#[derive(Default, Debug, Clone)]
pub struct Limits {
    pub fds: u64,
    pub threads: u64,
    pub procs: u64,
    pub max_file: u64,
    pub exec_args: u64,
    pub exec_bytes: u64,
    pub exec_str: u64,
    /// What a string counts beside its letters.
    pub exec_each: u64,
    /// The bytes are for the arguments and the environment together, not for each.
    pub exec_joint: bool,
    pub rw_clamp: u64,
    pub poll: u64,
    pub window_lo: u64,
    pub window_hi: u64,
}

#[derive(Debug, Default)]
pub struct Table {
    pub acts: BTreeMap<u32, Entry>,
    pub sub: BTreeMap<(u32, u64), Entry>,
    /// What a request with no arm answers, per switched call.
    pub sub_default: BTreeMap<u32, (i64, String)>,
    pub limits: Limits,
    pub limit_cites: BTreeMap<String, String>,
    pub uname: Vec<String>,
    /// Paths under /proc, /sys and /dev the layer names.
    pub special: Vec<String>,
    /// resource -> (cur, max); `None` = every other.
    pub rlimits: Vec<(Option<u64>, u64, u64)>,
    pub sock_domain: u64,
    pub sock_types: Vec<u64>,
    pub thread_flags: u64,
    pub hand: Vec<HandRow>,
    /// An arm with a condition (`72 if … =>`), by its hand line's key (`72-if`): where it is, and the condition's text.
    pub guards: BTreeMap<String, (String, String)>,
    /// Rows that shape an answer from outside the layer (`fs/vfs.rs`, `shell.rs`), by key.
    pub extra: BTreeMap<String, Entry>,
}

struct Func {
    file: String,
    line: usize,
    print: String,
    block: syn::Block,
}

struct Guard {
    /// `None`: what `fn handle` of `file` does before its table, for whatever numbers.
    nr: Option<u32>,
    file: String,
    line: usize,
    text: String,
    print: String,
}

struct Arm {
    nums: Vec<u64>,
    wild: bool,
    /// `if …` of the arm: it answers for its numbers sometimes.
    guard: Option<syn::Expr>,
    body: syn::Expr,
    line: usize,
}

pub struct Source {
    funcs: BTreeMap<String, Vec<Func>>,
    consts: BTreeMap<(String, String), syn::Expr>,
    strings: Vec<(String, usize, String)>,
    pub files: usize,
}

/// FNV-1a over the tokens, one space between them: comments and layout do not count.
pub fn fingerprint(ts: TokenStream) -> String {
    fn walk(ts: TokenStream, h: &mut u64) {
        let eat = |s: &str, h: &mut u64| {
            for b in s.bytes().chain(std::iter::once(b' ')) {
                *h = (*h ^ b as u64).wrapping_mul(0x100_0000_01b3);
            }
        };
        for t in ts {
            match t {
                TokenTree::Group(g) => {
                    eat(&format!("{:?}<", g.delimiter()), h);
                    walk(g.stream(), h);
                    eat(">", h);
                }
                other => eat(&other.to_string(), h),
            }
        }
    }
    let mut h = 0xcbf2_9ce4_8422_2325;
    walk(ts, &mut h);
    format!("{h:016x}")
}

struct Collect<'a> {
    file: String,
    src: &'a mut Source,
}

impl<'ast> Visit<'ast> for Collect<'_> {
    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        self.add(&f.sig, &f.block);
        visit::visit_item_fn(self, f);
    }
    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        self.add(&f.sig, &f.block);
        visit::visit_impl_item_fn(self, f);
    }
    fn visit_item_const(&mut self, c: &'ast syn::ItemConst) {
        self.src.consts.insert((self.file.clone(), c.ident.to_string()), (*c.expr).clone());
        visit::visit_item_const(self, c);
    }
    fn visit_lit_str(&mut self, l: &'ast syn::LitStr) {
        self.src.strings.push((self.file.clone(), l.span().start().line, l.value()));
    }
    fn visit_lit_byte_str(&mut self, l: &'ast syn::LitByteStr) {
        self.src.strings.push((self.file.clone(), l.span().start().line, String::from_utf8_lossy(&l.value()).into_owned()));
    }
    fn visit_attribute(&mut self, _: &'ast syn::Attribute) {} // doc comments are not strings of the program
}

impl Collect<'_> {
    fn add(&mut self, sig: &syn::Signature, block: &syn::Block) {
        let mut ts = sig.to_token_stream();
        ts.extend(block.to_token_stream());
        let f = Func { file: self.file.clone(), line: sig.span().start().line, print: fingerprint(ts), block: block.clone() };
        self.src.funcs.entry(sig.ident.to_string()).or_default().push(f);
    }
}

struct Matches<'a> {
    want: &'a str,
    out: Vec<syn::ExprMatch>,
}
impl<'ast> Visit<'ast> for Matches<'_> {
    fn visit_expr_match(&mut self, m: &'ast syn::ExprMatch) {
        if text(&*m.expr) == self.want {
            self.out.push(m.clone());
        }
        visit::visit_expr_match(self, m);
    }
}

pub fn text<T: ToTokens>(t: &T) -> String {
    t.to_token_stream().to_string()
}

impl Source {
    /// Read `dir` (the linuxabi folder) and the files outside it that hand lines name (`^path`, under the kernel's `src`).
    pub fn load(dir: &Path, outside: &BTreeSet<String>, problems: &mut Vec<String>) -> Source {
        let mut s = Source { funcs: BTreeMap::new(), consts: BTreeMap::new(), strings: Vec::new(), files: 0 };
        let mut files: Vec<(String, PathBuf)> = Vec::new();
        match std::fs::read_dir(dir) {
            Ok(rd) => {
                for e in rd.flatten() {
                    let n = e.file_name().to_string_lossy().into_owned();
                    // the known-answer batteries are callers of the layer, not the layer
                    if n.ends_with(".rs") && !n.starts_with("selfbuild") {
                        files.push((n, e.path()));
                    }
                }
            }
            Err(e) => problems.push(format!("{}: {e}", dir.display())),
        }
        files.sort();
        // <src>/arch/x86_64/linuxabi
        let src = dir.ancestors().nth(3).unwrap_or(dir).to_path_buf();
        for o in outside {
            files.push((format!("^{o}"), src.join(o)));
        }
        for (name, path) in files {
            let body = match std::fs::read_to_string(&path) {
                Ok(b) => b,
                Err(e) => {
                    problems.push(format!("{}: {e} (hand.tsv cites it)", path.display()));
                    continue;
                }
            };
            match syn::parse_file(&body) {
                Ok(f) => {
                    s.files += 1;
                    Collect { file: name, src: &mut s }.visit_file(&f);
                }
                Err(e) => problems.push(format!("{}:{}: does not parse: {e}", path.display(), e.span().start().line)),
            }
        }
        s
    }

    /// `name`, or `name#2` for the second function of that name in `file`.
    fn func(&self, file: &str, name: &str) -> Option<&Func> {
        if let Some((name, n)) = name.split_once('#') {
            let n: usize = n.parse().ok()?;
            return self.funcs.get(name)?.iter().filter(|f| f.file == file).nth(n.checked_sub(1)?);
        }
        let v = self.funcs.get(name)?;
        v.iter().find(|f| f.file == file).or_else(|| if v.len() == 1 { v.first() } else { None })
    }

    pub fn eval(&self, file: &str, e: &syn::Expr) -> Option<i128> {
        use syn::{BinOp, Expr, Lit, UnOp};
        Some(match e {
            Expr::Lit(l) => match &l.lit {
                Lit::Int(i) => i.base10_parse::<i128>().ok()?,
                Lit::Byte(b) => b.value() as i128,
                _ => return None,
            },
            Expr::Paren(p) => self.eval(file, &p.expr)?,
            Expr::Group(p) => self.eval(file, &p.expr)?,
            Expr::Cast(c) => self.eval(file, &c.expr)?,
            Expr::Unary(u) if matches!(u.op, UnOp::Neg(_)) => -self.eval(file, &u.expr)?,
            Expr::Binary(b) => {
                let (l, r) = (self.eval(file, &b.left)?, self.eval(file, &b.right)?);
                match b.op {
                    BinOp::Shl(_) => l << r,
                    BinOp::BitOr(_) => l | r,
                    BinOp::Add(_) => l + r,
                    BinOp::Sub(_) => l - r,
                    BinOp::Mul(_) => l * r,
                    _ => return None,
                }
            }
            Expr::Path(p) => {
                let t = text(&p.path).replace(' ', "");
                match t.as_str() {
                    "u64::MAX" => return Some(u64::MAX as i128),
                    "u32::MAX" => return Some(u32::MAX as i128),
                    "i64::MIN" => return Some(i64::MIN as i128),
                    _ => {}
                }
                let id = p.path.segments.last()?.ident.to_string();
                let here = self.consts.get(&(file.to_string(), id.clone())).map(|x| (file.to_string(), x.clone()));
                let (f, x) = here.or_else(|| {
                    // qualified or imported: the one constant of that name in the layer
                    let mut it = self.consts.iter().filter(|((_, n), _)| *n == id);
                    let first = it.next()?;
                    Some((first.0.0.clone(), first.1.clone()))
                })?;
                self.eval(&f, &x)?
            }
            _ => return None,
        })
    }

    /// The nested functions and consts of a body (`const VM: u64 = 0x100;` in `clone_thread`).
    fn arms(&self, file: &str, m: &syn::ExprMatch, what: &str, guards: bool, problems: &mut Vec<String>) -> Vec<Arm> {
        let mut out = Vec::new();
        for a in &m.arms {
            let line = a.pat.span().start().line;
            let (mut nums, mut wild) = (Vec::new(), false);
            let (pat, guard) = match &a.pat {
                syn::Pat::Guard(g) if guards => (&*g.pat, Some((*g.guard).clone())),
                p => (p, None),
            };
            // a condition on every other number would hide what the arms below answer
            if !self.pat(file, pat, &mut nums, &mut wild) || (guard.is_some() && wild) {
                problems.push(format!("{file}:{line}: an arm of {what} the reader does not know: `{}`", text(&a.pat)));
                continue;
            }
            out.push(Arm { nums, wild, guard, body: (*a.body).clone(), line });
        }
        out
    }

    fn pat(&self, file: &str, p: &syn::Pat, nums: &mut Vec<u64>, wild: &mut bool) -> bool {
        match p {
            syn::Pat::Wild(_) => *wild = true,
            syn::Pat::Lit(l) => match self.eval(file, &syn::Expr::Lit(l.clone())) {
                Some(v) => nums.push(v as u64),
                None => return false,
            },
            syn::Pat::Or(o) => return o.cases.iter().all(|c| self.pat(file, c, nums, wild)),
            syn::Pat::Range(r) => {
                let (Some(a), Some(b)) = (r.start.as_ref().and_then(|e| self.eval(file, e)), r.end.as_ref().and_then(|e| self.eval(file, e))) else {
                    return false;
                };
                let b = if matches!(r.limits, syn::RangeLimits::Closed(_)) { b } else { b - 1 };
                if b - a > 64 {
                    return false;
                }
                nums.extend((a..=b).map(|v| v as u64));
            }
            syn::Pat::Path(q) => match self.eval(file, &syn::Expr::Path(q.clone())) {
                Some(v) => nums.push(v as u64),
                None => return false,
            },
            syn::Pat::Ident(i) if i.subpat.is_none() => {
                let id = i.ident.to_string();
                match self.consts.iter().find(|((_, n), _)| *n == id).and_then(|((f, _), e)| self.eval(f, e)) {
                    Some(v) => nums.push(v as u64),
                    None => return false,
                }
            }
            _ => return false,
        }
        true
    }

    fn const_answer(&self, file: &str, e: &syn::Expr) -> Option<i64> {
        let e = match e {
            syn::Expr::Block(b) if b.block.stmts.len() == 1 => match &b.block.stmts[0] {
                syn::Stmt::Expr(x, None) => x.clone(),
                _ => return None,
            },
            x => x.clone(),
        };
        self.eval(file, &e).map(|v| v as i64)
    }

    /// The integer literals `f` compares with `lhs`, or hands to a method/function called `callee`.
    fn compared(&self, f: &Func, lhs: &str) -> Vec<u64> {
        struct C<'a>(&'a Source, &'a str, &'a str, Vec<u64>);
        impl<'ast> Visit<'ast> for C<'_> {
            fn visit_expr_binary(&mut self, b: &'ast syn::ExprBinary) {
                if matches!(b.op, syn::BinOp::Eq(_)) && text(&*b.left) == self.1 {
                    if let Some(v) = self.0.eval(self.2, &b.right) {
                        self.3.push(v as u64);
                    }
                }
                visit::visit_expr_binary(self, b);
            }
        }
        let mut c = C(self, lhs, &f.file, Vec::new());
        c.visit_block(&f.block);
        c.3
    }

    /// The numbers `dispatch` names: those that end the process (an `if` whose body calls `exit_current`), and any other.
    fn dispatched(&self, f: &Func) -> (Vec<u64>, Vec<u64>) {
        struct C(Vec<syn::ExprIf>);
        impl<'ast> Visit<'ast> for C {
            fn visit_expr_if(&mut self, i: &'ast syn::ExprIf) {
                self.0.push(i.clone());
                visit::visit_expr_if(self, i);
            }
        }
        let mut c = C(Vec::new());
        c.visit_block(&f.block);
        let mut ends = Vec::new();
        for i in c.0.iter().filter(|i| text(&i.then_branch).contains("exit_current (")) {
            let cond = &i.cond;
            ends.extend(self.compared(&Func { file: f.file.clone(), line: f.line, print: String::new(), block: syn::parse_quote!({ #cond }) }, "nr"));
        }
        let more = self.compared(f, "nr").into_iter().filter(|n| !ends.contains(n)).collect();
        (ends, more)
    }

    fn call_args(&self, f: &Func, callee: &str) -> Vec<Vec<syn::Expr>> {
        struct C<'a>(&'a str, Vec<Vec<syn::Expr>>);
        impl<'ast> Visit<'ast> for C<'_> {
            fn visit_expr_call(&mut self, c: &'ast syn::ExprCall) {
                if text(&*c.func).replace(' ', "").rsplit("::").next() == Some(self.0) {
                    self.1.push(c.args.iter().cloned().collect());
                }
                visit::visit_expr_call(self, c);
            }
            fn visit_expr_method_call(&mut self, c: &'ast syn::ExprMethodCall) {
                if c.method == self.0 {
                    self.1.push(c.args.iter().cloned().collect());
                }
                visit::visit_expr_method_call(self, c);
            }
        }
        let mut c = C(callee, Vec::new());
        c.visit_block(&f.block);
        c.1
    }
}

fn parse_hand(body: &str, problems: &mut Vec<String>) -> Vec<HandRow> {
    let mut out = Vec::new();
    for (i, l) in body.lines().enumerate() {
        if l.trim().is_empty() || l.starts_with('#') {
            continue;
        }
        let c: Vec<&str> = l.split('\t').collect();
        if c.len() != 7 {
            problems.push(format!("hand.tsv:{}: {} fields, 7 wanted", i + 1, c.len()));
            continue;
        }
        let r = HandRow {
            keys: c[0].into(), kind: c[1].into(), cite: c[2].into(), func: c[3].into(), print: c[4].into(), basis: c[5].into(), note: c[6].into(),
        };
        if !matches!(r.basis.as_str(), "-" | "read" | "inferred") {
            problems.push(format!("hand.tsv:{}: basis `{}` is not -, read or inferred", i + 1, r.basis));
        }
        if !matches!(r.kind.as_str(), "linux" | "absent" | "note") && !SHAPES.contains(&r.kind.as_str()) {
            problems.push(format!("hand.tsv:{}: `{}` names no shape", i + 1, r.kind));
        }
        out.push(r);
    }
    out
}

/// `16`, `72/1030`, `4,6,262`, or a word (a row about code no number names).
fn keys(k: &str) -> Vec<Result<(u32, Option<u64>), String>> {
    k.split(',')
        .map(|p| {
            let num = |s: &str| if let Some(h) = s.strip_prefix("0x") { u64::from_str_radix(h, 16).ok() } else { s.parse().ok() };
            match p.split_once('/') {
                Some((a, b)) => match (num(a), num(b)) {
                    (Some(a), Some(b)) => Ok((a as u32, Some(b))),
                    _ => Err(p.to_string()),
                },
                None => num(p).map(|n| (n as u32, None)).ok_or(p.to_string()),
            }
        })
        .collect()
}

/// Read the layer at `dir` with the hand file's text. `Err` = every place it does not understand.
pub fn table(dir: &Path, hand_text: &str) -> Result<Table, Vec<String>> {
    let mut pr: Vec<String> = Vec::new();
    let hand = parse_hand(hand_text, &mut pr);
    let outside: BTreeSet<String> = hand.iter().filter_map(|r| r.cite.strip_prefix('^')).filter_map(|c| c.rsplit_once(':')).map(|(f, _)| f.to_string()).collect();
    let src = Source::load(dir, &outside, &mut pr);
    let mut t = Table::default();

    // --- the numbers served, and by which arm ---
    let mut served: BTreeMap<u32, (String, usize, syn::Expr)> = BTreeMap::new();
    let mut guards: BTreeMap<String, Guard> = BTreeMap::new();
    // the first table's last arm asks the second, and so on: the reader follows them by name
    let (mut next, mut asked) = (Some("sys.rs".to_string()), BTreeSet::new());
    while let Some(file) = next.take().filter(|f| asked.insert(f.clone())) {
        let Some(f) = src.func(&file, "handle").filter(|f| f.file == file) else {
            pr.push(format!("{file}: no fn handle: the reader does not know where this copy keeps its table"));
            continue;
        };
        let mut m = Matches { want: "nr", out: Vec::new() };
        m.visit_block(&f.block);
        if m.out.len() != 1 {
            pr.push(format!("{file}:{}: fn handle has {} `match nr`, 1 wanted", f.line, m.out.len()));
            continue;
        }
        // what stands before the table may answer instead of it
        for (k, st) in f.block.stmts.iter().filter(|s| before_table(s)).enumerate() {
            let key = format!("{}-if{}", file.trim_end_matches(".rs"), if k == 0 { String::new() } else { format!("#{}", k + 1) });
            let said = if let syn::Stmt::Expr(syn::Expr::If(i), _) = st { text(&*i.cond) } else { text(st) };
            guards.insert(key, Guard { nr: None, file: file.clone(), line: st.span().start().line, text: said, print: fingerprint(st.to_token_stream()) });
        }
        for a in src.arms(&file, &m.out[0], "the syscall table", true, &mut pr) {
            if a.wild {
                next = table_after(&a.body);
            }
            for n in a.nums {
                match &a.guard {
                    // an arm below one that answers for its number always is dead
                    _ if served.contains_key(&(n as u32)) => {}
                    Some(g) => {
                        let mut key = format!("{n}-if");
                        for k in 2.. {
                            if !guards.contains_key(&key) {
                                break;
                            }
                            key = format!("{n}-if#{k}");
                        }
                        let body = &a.body;
                        guards.insert(key, Guard { nr: Some(n as u32), file: file.clone(), line: a.line, text: text(g), print: fingerprint(quote::quote!(if #g => #body)) });
                    }
                    None => {
                        served.insert(n as u32, (file.clone(), a.line, a.body.clone()));
                    }
                }
            }
        }
    }
    for (k, g) in &guards {
        if let Some(n) = g.nr.filter(|n| !served.contains_key(n)) {
            pr.push(format!("{}:{}: call {n} ({}) is served only `if {}`: the reader does not know what it answers otherwise", g.file, g.line, crate::names::name(n), clip(&g.text)));
        }
        t.guards.insert(k.clone(), (format!("{}:{}", g.file, g.line), g.text.clone()));
    }
    match src.func("mod.rs", "dispatch") {
        Some(f) => {
            let (ends, more) = src.dispatched(f);
            // a call it does more for than end the process: the answer is the table's, the rest a hand line of `dispatch` says
            for n in more {
                if !hand.iter().any(|r| r.func == "dispatch" && keys(&r.keys).contains(&Ok((n as u32, None)))) {
                    pr.push(format!("mod.rs:{}: fn dispatch does more for call {n} ({}) than ask the table, and hand.tsv has no line `{n}` of fn dispatch for it", f.line, crate::names::name(n as u32)));
                }
            }
            if ends.is_empty() {
                pr.push(format!("mod.rs:{}: fn dispatch names no exit number", f.line));
            }
            for n in ends {
                let e: syn::Expr = syn::parse_quote!(exit());
                served.insert(n as u32, ("mod.rs".into(), f.line, e));
            }
        }
        None => pr.push("mod.rs: no fn dispatch".into()),
    }

    // --- the hand rows: fingerprints, then who answers for which number ---
    let mut by_key: BTreeMap<(u32, Option<u64>), HandRow> = BTreeMap::new();
    for r in &hand {
        let Some((file, _)) = r.cite.rsplit_once(':') else {
            pr.push(format!("hand.tsv `{}`: cite `{}` is not file:line", r.keys, r.cite));
            continue;
        };
        let ks = keys(&r.keys);
        let (now, line, wher) = if r.func == "guard" {
            let first = r.keys.split(',').next().unwrap_or("");
            match guards.get(first) {
                Some(g) => (g.print.clone(), g.line, g.file.clone()),
                None => {
                    pr.push(format!("hand.tsv `{}`: no arm with a condition for that number in this copy", r.keys));
                    continue;
                }
            }
        } else if r.func == "arm" {
            let first = ks.iter().find_map(|k| k.as_ref().ok()).and_then(|(n, _)| served.get(n));
            match first {
                Some((f, l, body)) => (fingerprint(body.to_token_stream()), *l, f.clone()),
                None => {
                    pr.push(format!("hand.tsv `{}`: no arm of that number in this copy", r.keys));
                    continue;
                }
            }
        } else {
            match src.func(file, &r.func) {
                Some(f) => (f.print.clone(), f.line, f.file.clone()),
                None => {
                    pr.push(format!("hand.tsv `{}`: fn {} is not in {file} (nor alone elsewhere) in this copy", r.keys, r.func));
                    continue;
                }
            }
        };
        if now != r.print {
            pr.push(format!(
                "{wher}:{line}: {} changed since hand.tsv `{}` was written ({} -> {now}). Read it; the line said: {} | {}",
                if r.func == "arm" || r.func == "guard" { "this arm".to_string() } else { format!("fn {}", r.func) },
                r.keys, r.print, r.kind, r.note
            ));
        }
        let mut r = r.clone();
        r.cite = format!("{wher}:{line}");
        for k in ks {
            match k {
                Ok((n, s)) => {
                    if by_key.insert((n, s), r.clone()).is_some() {
                        pr.push(format!("hand.tsv: two lines for {n}{}", s.map_or(String::new(), |s| format!("/{s}"))));
                    }
                }
                Err(w) => {
                    t.extra.insert(w, entry(&r));
                }
            }
        }
        t.hand.push(r);
    }

    for (k, g) in &guards {
        if !hand.iter().any(|r| r.func == "guard" && r.keys.split(',').any(|x| x == k)) {
            pr.push(match g.nr {
                Some(n) => format!(
                    "{}:{}: call {n} ({}) has an arm with a condition and hand.tsv has no line `{k}` for it: `if {}` ({})",
                    g.file, g.line, crate::names::name(n), clip(&g.text), g.print
                ),
                None => format!("{}:{}: fn handle does something before its table and hand.tsv has no line `{k}` for it: `{}` ({})", g.file, g.line, clip(&g.text), g.print),
            });
        }
    }
    for (n, (file, line, body)) in &served {
        let cite = format!("{file}:{line}");
        if let Some(r) = by_key.get(&(*n, None)) {
            if r.kind != "absent" {
                t.acts.insert(*n, entry(r));
            }
            continue;
        }
        match src.const_answer(file, body) {
            Some(-38) => {}
            Some(v) if v != i64::MIN => {
                t.acts.insert(*n, Entry { kind: Kind::Const(v), cite, basis: "-".into(), note: "a constant in the source".into() });
            }
            _ => pr.push(format!(
                "{cite}: call {n} ({}) is served here and hand.tsv has no line for it: `{}`",
                crate::names::name(*n), clip(&text(body))
            )),
        }
    }
    for ((n, s), r) in &by_key {
        if s.is_none() && !served.contains_key(n) {
            pr.push(format!("hand.tsv `{}`: call {n} ({}) is not served in this copy any more", r.keys, crate::names::name(*n)));
        }
    }

    // --- the calls read a level deeper ---
    for (n, func, scrut) in SWITCHES {
        let Some((file, line, body)) = served.get(n) else { continue };
        let (file, line, ms) = match func {
            Some(f) => match self::Source::func(&src, file, f) {
                Some(f) => {
                    let mut m = Matches { want: scrut, out: Vec::new() };
                    m.visit_block(&f.block);
                    (f.file.clone(), f.line, m.out)
                }
                None => {
                    pr.push(format!("{file}:{line}: fn {f} (call {n}) is not there"));
                    continue;
                }
            },
            None => {
                let mut m = Matches { want: scrut, out: Vec::new() };
                m.visit_expr(body);
                (file.clone(), *line, m.out)
            }
        };
        if ms.len() != 1 {
            pr.push(format!("{file}:{line}: call {n} ({}): {} `match {scrut}`, 1 wanted", crate::names::name(*n), ms.len()));
            continue;
        }
        for a in src.arms(&file, &ms[0], &format!("call {n}"), false, &mut pr) {
            if a.wild {
                match src.const_answer(&file, &a.body).or_else(|| last_const(&src, &file, &a.body)) {
                    Some(v) => {
                        t.sub_default.insert(*n, (v, format!("{file}:{}", a.line)));
                    }
                    None => pr.push(format!("{file}:{}: what call {n} answers to an unknown request is not a constant", a.line)),
                }
            }
            for s in &a.nums {
                let cite = format!("{file}:{}", a.line);
                match (by_key.get(&(*n, Some(*s))), src.const_answer(&file, &a.body)) {
                    (Some(r), _) => {
                        let mut e = entry(r);
                        e.cite = cite;
                        t.sub.insert((*n, *s), e);
                    }
                    (None, Some(v)) => {
                        t.sub.insert((*n, *s), Entry { kind: Kind::Const(v), cite, basis: "-".into(), note: "a constant in the source".into() });
                    }
                    (None, None) => pr.push(format!("{cite}: call {n} ({}) request {s:#x} is served and hand.tsv has no line `{n}/{s:#x}`", crate::names::name(*n))),
                }
            }
        }
        // the requests that an arm with a condition takes before the switch: the hand lines name them
        if guards.values().any(|g| g.nr == Some(*n)) {
            for ((_, s), r) in by_key.range((*n, Some(0))..=(*n, Some(u64::MAX))) {
                if let Some(s) = s {
                    t.sub.entry((*n, *s)).or_insert_with(|| entry(r));
                }
            }
        }
    }
    // ioctl is an if-chain over a[1]
    if let Some((file, line, body)) = served.get(&16) {
        let f = Func { file: file.clone(), line: *line, print: String::new(), block: syn::parse_quote!({ #body }) };
        let mut reqs: BTreeSet<u64> = src.compared(&f, "a [1]").into_iter().collect();
        // a copy may ask `fd_ioctl` first: a switch on the request, its last arm `return None`
        if !src.call_args(&f, "fd_ioctl").is_empty() {
            let mut m = Matches { want: "req", out: Vec::new() };
            let g = src.funcs.get("fd_ioctl").and_then(|v| v.first());
            g.iter().for_each(|g| m.visit_block(&g.block));
            match (g, m.out.as_slice()) {
                (Some(g), [one]) => reqs.extend(src.arms(&g.file, one, "fd_ioctl", false, &mut pr).into_iter().flat_map(|a| a.nums)),
                _ => pr.push(format!("{file}:{line}: ioctl asks fd_ioctl, and the reader finds no single `match req` in it")),
            }
        }
        for s in reqs {
            match by_key.get(&(16, Some(s))) {
                Some(r) => {
                    t.sub.insert((16, s), entry(r));
                }
                None => pr.push(format!("{file}:{line}: ioctl request {s:#x} is served and hand.tsv has no line `16/{s:#x}`")),
            }
        }
        match last_const(&src, file, body) {
            Some(v) => {
                t.sub_default.insert(16, (v, format!("{file}:{line}")));
            }
            None => pr.push(format!("{file}:{line}: what ioctl answers to an unknown request is not a constant")),
        }
    }

    // --- the numbers in the source ---
    let mut lim = |name: &str, file: &str, cst: &str, pr: &mut Vec<String>| -> u64 {
        let v = src.consts.get(&(file.to_string(), cst.to_string())).and_then(|e| src.eval(file, e));
        match v {
            Some(v) => {
                let line = src.consts[&(file.to_string(), cst.to_string())].span().start().line;
                t.limit_cites.insert(name.into(), format!("{file}:{line}"));
                v as u64
            }
            None => {
                pr.push(format!("{file}: no constant {cst} the reader can evaluate"));
                0
            }
        }
    };
    let mut l = Limits {
        fds: lim("fds", "sys.rs", "MAX_FD", &mut pr),
        threads: lim("threads", "thread.rs", "MAX_THREADS", &mut pr),
        procs: lim("procs", "proc.rs", "MAX_PROCS", &mut pr),
        max_file: lim("max_file", "sys3.rs", "MAX_FILE", &mut pr),
        window_lo: lim("window", "elf.rs", "IMAGE_FLOOR", &mut pr),
        ..Default::default()
    };
    // IMAGE_LIMIT = una_abi::USER_WINDOW_BYTES, the crate beside the kernel
    let abi = dir.ancestors().nth(5).map(|p| p.join("una-abi/src/lib.rs"));
    l.window_hi = abi
        .as_ref()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|b| syn::parse_file(&b).ok())
        .and_then(|f| f.items.into_iter().find_map(|i| match i { syn::Item::Const(c) if c.ident == "USER_WINDOW_BYTES" => src.eval("sys.rs", &c.expr), _ => None }))
        .map(|v| v as u64)
        .unwrap_or_else(|| {
            pr.push(format!("USER_WINDOW_BYTES (elf.rs IMAGE_LIMIT) not found in {}", abi.map_or("?".into(), |p| p.display().to_string())));
            0
        });
    let nums = |file: &str, func: &str, callee: &str, at: usize, pr: &mut Vec<String>| -> u64 {
        let v: BTreeSet<i128> = src.func(file, func).map(|f| src.call_args(f, callee)).unwrap_or_default().iter().filter_map(|a| a.get(at)).filter_map(|e| src.eval(file, e)).collect();
        if v.len() == 1 {
            return *v.first().unwrap() as u64;
        }
        pr.push(format!("{file}: fn {func}: {} different constants handed to {callee}, 1 wanted", v.len()));
        0
    };
    // two forms: a number and bytes for each list, or ARG_BYTES for both together
    if let Some(v) = src.consts.get(&("proc.rs".into(), "ARG_BYTES".into())).and_then(|e| src.eval("proc.rs", e)) {
        (l.exec_args, l.exec_bytes, l.exec_joint) = (u64::MAX, v as u64, true);
        l.exec_each = src.func("proc.rs", "read_strv").and_then(|f| beside_len(&src, f)).unwrap_or_else(|| {
            pr.push("proc.rs: fn read_strv: no `s.len() + <number>`".into());
            0
        });
    } else {
        l.exec_args = nums("proc.rs", "execve", "read_strv", 2, &mut pr);
        l.exec_bytes = nums("proc.rs", "execve", "read_strv", 3, &mut pr);
        l.exec_each = 1;
    }
    l.exec_str = nums("proc.rs", "read_strv", "read_cstr", 1, &mut pr);
    l.rw_clamp = nums("sys.rs", "do_read", "min", 0, &mut pr);
    if nums("sys.rs", "do_write", "min", 0, &mut pr) != l.rw_clamp {
        pr.push("sys.rs: do_read and do_write clamp to different sizes".into());
    }
    l.poll = src.func("sys.rs", "do_poll").and_then(|f| first_gt(&src, f, "n")).unwrap_or_else(|| {
        pr.push("sys.rs: fn do_poll: no `n > <limit>`".into());
        0
    });
    t.limits = l;

    match src.func("sys.rs", "rlimit") {
        Some(f) => {
            let mut m = Matches { want: "res", out: Vec::new() };
            m.visit_block(&f.block);
            for a in m.out.first().map(|m| src.arms("sys.rs", m, "rlimit", false, &mut pr)).unwrap_or_default() {
                let pair = match &a.body {
                    syn::Expr::Tuple(tp) if tp.elems.len() == 2 => src.eval("sys.rs", &tp.elems[0]).zip(src.eval("sys.rs", &tp.elems[1])),
                    _ => None,
                };
                let Some((c, x)) = pair else {
                    pr.push(format!("sys.rs:{}: an rlimit arm that is not a pair of constants", a.line));
                    continue;
                };
                if a.wild {
                    t.rlimits.push((None, c as u64, x as u64));
                }
                t.rlimits.extend(a.nums.iter().map(|n| (Some(*n), c as u64, x as u64)));
            }
        }
        None => pr.push("sys.rs: no fn rlimit".into()),
    }
    if let Some((file, line, body)) = served.get(&63) {
        struct S(Vec<String>);
        impl<'ast> Visit<'ast> for S {
            fn visit_lit_str(&mut self, l: &'ast syn::LitStr) {
                self.0.push(l.value());
            }
        }
        let mut s = S(Vec::new());
        s.visit_expr(body);
        if s.0.len() != 6 {
            pr.push(format!("{file}:{line}: uname has {} strings, 6 wanted", s.0.len()));
        }
        t.uname = s.0;
    }
    match src.func("sys3.rs", "socketpair") {
        Some(f) => {
            struct S<'a>(&'a Source, Option<u64>, Vec<u64>);
            impl<'ast> Visit<'ast> for S<'_> {
                fn visit_expr_binary(&mut self, b: &'ast syn::ExprBinary) {
                    if matches!(b.op, syn::BinOp::Ne(_)) && text(&*b.left) == "domain" {
                        self.1 = self.0.eval("sys3.rs", &b.right).map(|v| v as u64);
                    }
                    visit::visit_expr_binary(self, b);
                }
                fn visit_macro(&mut self, m: &'ast syn::Macro) {
                    if m.path.is_ident("matches") {
                        for t in m.tokens.clone().into_iter().skip(1) {
                            if let TokenTree::Literal(l) = &t {
                                self.2.extend(l.to_string().parse::<u64>().ok());
                            }
                        }
                    }
                }
            }
            let mut s = S(&src, None, Vec::new());
            s.visit_block(&f.block);
            match (s.1, s.2.is_empty()) {
                (Some(d), false) => (t.sock_domain, t.sock_types) = (d, s.2),
                _ => pr.push(format!("sys3.rs:{}: socketpair's domain and types are not where the reader looks", f.line)),
            }
        }
        None => pr.push("sys3.rs: no fn socketpair".into()),
    }
    // clone_thread: `let need = VM | FS | FILES | SIGHAND | THREAD;`
    let need = src.func("thread.rs", "clone_thread").and_then(|f| {
        f.block.stmts.iter().find_map(|s| match s {
            syn::Stmt::Local(l) if text(&l.pat) == "need" => l.init.as_ref().and_then(|i| src.eval("thread.rs", &i.expr)),
            _ => None,
        })
    });
    match need {
        Some(v) => t.thread_flags = v as u64,
        None => pr.push("thread.rs: fn clone_thread: no `let need = <flags>`".into()),
    }
    for (f, line, s) in &src.strings {
        if ["/proc", "/sys/", "/dev"].iter().any(|p| s.starts_with(p)) && !f.starts_with('^') {
            let line_of = hand.iter().any(|r| r.keys.split(',').any(|k| k.strip_prefix("path:") == Some(s)));
            if s != "/proc/self/exe" && !line_of {
                pr.push(format!("{f}:{line}: names {s:?}, a path the lane does not know how the layer serves"));
            }
            // a path a hand line calls Linux's own is there for the program; one it only notes is not
            let there = !line_of || t.extra.get(&format!("path:{s}")).is_some_and(|e| e.kind == Kind::Linux);
            if there && !t.special.contains(s) {
                t.special.push(s.clone());
            }
        }
    }
    if !pr.is_empty() {
        return Err(pr);
    }
    Ok(t)
}

fn entry(r: &HandRow) -> Entry {
    let kind = if r.kind == "linux" { Kind::Linux } else { Kind::Shape(r.kind.clone()) };
    Entry { kind, cite: r.cite.clone(), basis: r.basis.clone(), note: r.note.clone() }
}

fn clip(s: &str) -> String {
    if s.chars().count() > 90 { s.chars().take(90).collect::<String>() + "…" } else { s.to_string() }
}

/// The constant the last `else` (or the block's last expression) gives.
fn last_const(src: &Source, file: &str, e: &syn::Expr) -> Option<i64> {
    match e {
        syn::Expr::Block(b) => match b.block.stmts.last()? {
            syn::Stmt::Expr(x, None) => last_const(src, file, x),
            _ => None,
        },
        syn::Expr::If(i) => last_const(src, file, &i.else_branch.as_ref()?.1),
        x => src.eval(file, x).map(|v| v as i64),
    }
}

fn first_gt(src: &Source, f: &Func, lhs: &str) -> Option<u64> {
    struct C<'a>(&'a Source, &'a str, &'a str, Option<u64>);
    impl<'ast> Visit<'ast> for C<'_> {
        fn visit_expr_binary(&mut self, b: &'ast syn::ExprBinary) {
            if self.3.is_none() && matches!(b.op, syn::BinOp::Gt(_)) && text(&*b.left) == self.1 {
                self.3 = self.0.eval(self.2, &b.right).map(|v| v as u64);
            }
            visit::visit_expr_binary(self, b);
        }
    }
    let mut c = C(src, lhs, &f.file, None);
    c.visit_block(&f.block);
    c.3
}

/// `s.len() + 9` in a body: the 9.
fn beside_len(src: &Source, f: &Func) -> Option<u64> {
    struct C<'a>(&'a Source, &'a str, Option<u64>);
    impl<'ast> Visit<'ast> for C<'_> {
        fn visit_expr_binary(&mut self, b: &'ast syn::ExprBinary) {
            if matches!(b.op, syn::BinOp::Add(_)) && text(&*b.left) == "s . len ()" {
                self.2 = self.0.eval(self.1, &b.right).map(|v| v as u64);
            }
            visit::visit_expr_binary(self, b);
        }
    }
    let mut c = C(src, &f.file, None);
    c.visit_block(&f.block);
    c.2
}

/// The file whose `handle` a table's last arm asks: `super::sys2::handle(..)` -> `sys2.rs`.
fn table_after(e: &syn::Expr) -> Option<String> {
    struct C(Option<String>);
    impl<'ast> Visit<'ast> for C {
        fn visit_expr_call(&mut self, c: &'ast syn::ExprCall) {
            let f = text(&*c.func).replace(' ', "");
            let mut p = f.rsplit("::");
            if p.next() == Some("handle") {
                self.0 = p.next().map(|m| format!("{m}.rs"));
            }
            visit::visit_expr_call(self, c);
        }
    }
    let mut c = C(None);
    c.visit_expr(e);
    c.0
}

/// A statement of `fn handle` that is neither its table nor a name thrown away (`let _ = info;`).
fn before_table(s: &syn::Stmt) -> bool {
    let mut m = Matches { want: "nr", out: Vec::new() };
    m.visit_stmt(s);
    m.out.is_empty() && !matches!(s, syn::Stmt::Local(l) if matches!(l.pat, syn::Pat::Wild(_)))
}
