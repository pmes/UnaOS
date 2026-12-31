// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Obsidian — shared-core
//!
//! SELFNAMES (LEDGER SR2184): a linker symbol's name as a person reads it. Both of Rust's manglings: v0 (`_R…`, RFC 2603) and
//! the older one (`_ZN…E`).
//!
//! The text is `llvm-nm -C`'s, byte for byte (LLVM 23.1.4): crate hashes of v0 are left out, a lifetime past `'z` is `'z1`, an
//! older name keeps its hash and its `$LT$`, a suffix after a dot stands in brackets. C++, D and MSVC names, which llvm-nm
//! reads too, are not read here. The grammar was read in RFC 2603 as rustc-demangle 0.1.28 carries it out (the toolchain's
//! rust-src holds it); the code is ours, and where the two print differently LLVM is followed.
//!
//! A name is not trusted. The caller says how deep it may nest and how many steps it may take, and gives the buffer: a v0
//! name can point back into itself, so a short one can ask for output without end. Past any limit, and for whatever is not
//! a whole name, the answer is `None`: print the name as it stands. No allocator, no `unsafe`.

#![no_std]
#![forbid(unsafe_code)]

/// How far a name may go. A step is one path, type, const, list member or bound lifetime, or 64 bytes moved for punycode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub depth: u32,
    pub steps: u32,
}

/// A name read whole, and what it took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Name<'b> {
    pub text: &'b str,
    pub depth: u32,
    pub steps: u32,
}

/// `name` as a person reads it, in `buf`. `None`: it is no Rust name, or passes a limit, or does not fit; what `buf` holds then
/// means nothing.
pub fn demangle<'b>(name: &[u8], limits: Limits, buf: &'b mut [u8]) -> Option<Name<'b>> {
    // One more underscore in front is how some systems write every symbol.
    let name = name.strip_prefix(b"_").filter(|n| n.starts_with(b"_R") || n.starts_with(b"_ZN")).unwrap_or(name);
    let mut r = Reader { input: &[], at: 0, print: true, level: 0, bound: 0, limits, depth: 0, steps: 0, out: Out { buf, len: 0 } };
    if let Some(rest) = name.strip_prefix(b"_R") {
        let dot = rest.iter().position(|&c| c == b'.').unwrap_or(rest.len());
        let (input, suffix) = rest.split_at(dot);
        r.input = input;
        r.path(false, false)?;
        if r.at != input.len() {
            // The crate that asked for this copy: read, not printed.
            r.quiet(|r| r.path(false, false).map(drop))?;
        }
        if r.at != input.len() {
            return None;
        }
        r.suffix(suffix)?;
    } else {
        r.input = name.strip_prefix(b"_ZN")?;
        r.older()?;
    }
    let Reader { depth, steps, out: Out { buf, len }, .. } = r;
    Some(Name { text: core::str::from_utf8(buf.get(..len)?).ok()?, depth, steps })
}

struct Out<'b> {
    buf: &'b mut [u8],
    len: usize,
}

struct Reader<'a, 'b> {
    input: &'a [u8],
    at: usize,
    print: bool,
    level: u32,
    /// Lifetimes named by the `for<…>` around this place.
    bound: u64,
    limits: Limits,
    depth: u32,
    steps: u32,
    out: Out<'b>,
}

/// Printed as it is, or decoded first.
struct Ident<'a> {
    name: &'a [u8],
    punycode: bool,
}

fn basic(tag: u8) -> Option<&'static str> {
    Some(match tag {
        b'a' => "i8",
        b'b' => "bool",
        b'c' => "char",
        b'd' => "f64",
        b'e' => "str",
        b'f' => "f32",
        b'h' => "u8",
        b'i' => "isize",
        b'j' => "usize",
        b'l' => "i32",
        b'm' => "u32",
        b'n' => "i128",
        b'o' => "u128",
        b'p' => "_",
        b's' => "i16",
        b't' => "u16",
        b'u' => "()",
        b'v' => "...",
        b'x' => "i64",
        b'y' => "u64",
        b'z' => "!",
        _ => return None,
    })
}

impl<'a> Reader<'a, '_> {
    // ---- printing
    fn put(&mut self, s: &[u8]) -> Option<()> {
        if self.print {
            let end = self.out.len.checked_add(s.len())?;
            self.out.buf.get_mut(self.out.len..end)?.copy_from_slice(s);
            self.out.len = end;
        }
        Some(())
    }
    fn say(&mut self, s: &str) -> Option<()> {
        self.put(s.as_bytes())
    }
    fn number(&mut self, mut n: u64) -> Option<()> {
        let mut d = [0u8; 20];
        let mut at = d.len();
        loop {
            at -= 1;
            d[at] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                return self.put(&d[at..]);
            }
        }
    }
    fn suffix(&mut self, s: &[u8]) -> Option<()> {
        if s.is_empty() {
            return Some(());
        }
        self.say(" (")?;
        self.put(s)?;
        self.say(")")
    }
    fn quiet(&mut self, f: impl FnOnce(&mut Self) -> Option<()>) -> Option<()> {
        let was = core::mem::replace(&mut self.print, false);
        f(self)?;
        self.print = was;
        Some(())
    }

    // ---- limits
    fn step(&mut self, n: u32) -> Option<()> {
        self.steps = self.steps.checked_add(n).filter(|&s| s <= self.limits.steps)?;
        Some(())
    }
    /// One production inside another.
    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        self.step(1)?;
        if self.level >= self.limits.depth {
            return None;
        }
        self.level += 1;
        self.depth = self.depth.max(self.level);
        let r = f(self)?;
        self.level -= 1;
        Some(r)
    }

    // ---- the letters
    fn look(&self) -> Option<u8> {
        self.input.get(self.at).copied()
    }
    fn next(&mut self) -> Option<u8> {
        let c = self.look()?;
        self.at += 1;
        Some(c)
    }
    fn eat(&mut self, c: u8) -> bool {
        let is = self.look() == Some(c);
        self.at += is as usize;
        is
    }
    fn base62(&mut self) -> Option<u64> {
        if self.eat(b'_') {
            return Some(0);
        }
        let mut n = 0u64;
        loop {
            let d = match self.next()? {
                b'_' => return n.checked_add(1),
                c @ b'0'..=b'9' => c - b'0',
                c @ b'a'..=b'z' => c - b'a' + 10,
                c @ b'A'..=b'Z' => c - b'A' + 36,
                _ => return None,
            };
            n = n.checked_mul(62)?.checked_add(d as u64)?;
        }
    }
    fn optional62(&mut self, tag: u8) -> Option<u64> {
        if self.eat(tag) { self.base62()?.checked_add(1) } else { Some(0) }
    }
    fn decimal(&mut self) -> Option<usize> {
        let first = self.next().filter(u8::is_ascii_digit)?;
        let mut n = (first - b'0') as usize;
        while n > 0 && self.look().is_some_and(|c| c.is_ascii_digit()) {
            n = n.checked_mul(10)?.checked_add((self.next()? - b'0') as usize)?;
        }
        Some(n)
    }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let s = self.input.get(self.at..end)?;
        self.at = end;
        Some(s)
    }
    fn ident(&mut self) -> Option<Ident<'a>> {
        let punycode = self.eat(b'u');
        let n = self.decimal()?;
        self.eat(b'_');
        let name = self.take(n)?;
        name.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_').then_some(Ident { name, punycode })
    }
    /// The digits of a const, and their value where it fits.
    fn hex(&mut self) -> Option<(&'a [u8], u64)> {
        let from = self.at;
        let mut n = 0u64;
        while let Some(c) = self.next() {
            let d = match c {
                b'_' if self.at - from > 1 => return Some((&self.input[from..self.at - 1], n)),
                b'0'..=b'9' => c - b'0',
                b'a'..=b'f' => c - b'a' + 10,
                _ => return None,
            };
            if self.at - from == 2 && self.input[from] == b'0' {
                return None; // no zeros in front
            }
            n = n << 4 | d as u64;
        }
        None
    }

    // ---- names
    fn name(&mut self, i: Ident<'a>) -> Option<()> {
        if i.punycode { self.punycode(i.name) } else { self.put(i.name) }
    }
    /// RFC 3492 with `_` for the last `-`, decoded in the output itself.
    fn punycode(&mut self, s: &[u8]) -> Option<()> {
        if !self.print {
            return Some(());
        }
        let cut = s.iter().rposition(|&c| c == b'_');
        let mut code = &s[cut.map_or(0, |c| c + 1)..];
        let start = self.out.len;
        self.put(&s[..cut.unwrap_or(0)])?;
        let mut count = cut.unwrap_or(0) as u64; // letters so far
        let (mut n, mut i, mut bias, mut damp) = (0x80u64, 0u64, 72u64, 700u64);
        while !code.is_empty() {
            let (was, mut w, mut k) = (i, 1u64, 36u64);
            loop {
                let (&c, rest) = code.split_first()?;
                code = rest;
                let d = match c {
                    b'a'..=b'z' => c - b'a',
                    b'0'..=b'9' => c - b'0' + 26,
                    _ => return None,
                } as u64;
                i = i.checked_add(d.checked_mul(w)?)?;
                let t = k.saturating_sub(bias).clamp(1, 26);
                if d < t {
                    break;
                }
                w = w.checked_mul(36 - t)?;
                k += 36;
            }
            count += 1;
            let mut delta = (i - was) / damp;
            damp = 2;
            delta += delta / count;
            k = 0;
            while delta > 455 {
                delta /= 35;
                k += 36;
            }
            bias = k + 36 * delta / (delta + 38);
            n = n.checked_add(i / count)?;
            i %= count;
            let mut utf8 = [0u8; 4];
            let c = char::from_u32(u32::try_from(n).ok()?)?.encode_utf8(&mut utf8).as_bytes();
            // The place of letter i, then room for the new one.
            let text = self.out.buf.get(start..self.out.len)?;
            let at = start + text.iter().enumerate().filter(|(_, b)| **b & 0xC0 != 0x80).nth(i as usize).map_or(text.len(), |(p, _)| p);
            let end = self.out.len.checked_add(c.len()).filter(|&e| e <= self.out.buf.len())?;
            self.step(1 + u32::try_from(text.len() / 64).ok()?)?;
            self.out.buf.copy_within(at..self.out.len, at + c.len());
            self.out.buf[at..at + c.len()].copy_from_slice(c);
            self.out.len = end;
            i += 1;
        }
        Some(())
    }
    fn lifetime(&mut self, index: u64) -> Option<()> {
        if index == 0 {
            return self.say("'_");
        }
        let depth = self.bound.checked_sub(index)?;
        self.say("'")?;
        if depth < 26 {
            return self.put(&[b'a' + depth as u8]);
        }
        self.say("z")?;
        self.number(depth - 25)
    }

    // ---- the grammar
    /// `in_type`: generics follow at once, without `::`. `open`: leave the `>` of generics to the caller; says whether it did.
    fn path(&mut self, in_type: bool, open: bool) -> Option<bool> {
        self.nested(|r| {
            match r.next()? {
                b'C' => {
                    r.optional62(b's')?;
                    let i = r.ident()?;
                    r.name(i)?;
                }
                b'M' => {
                    r.impl_path(in_type)?;
                    r.say("<")?;
                    r.ty()?;
                    r.say(">")?;
                }
                tag @ (b'X' | b'Y') => {
                    if tag == b'X' {
                        r.impl_path(in_type)?;
                    }
                    r.say("<")?;
                    r.ty()?;
                    r.say(" as ")?;
                    r.path(true, false)?;
                    r.say(">")?;
                }
                b'N' => {
                    let space = r.next().filter(u8::is_ascii_alphabetic)?;
                    r.path(in_type, false)?;
                    let which = r.optional62(b's')?;
                    let i = r.ident()?;
                    if space.is_ascii_uppercase() {
                        r.say("::{")?;
                        match space {
                            b'C' => r.say("closure")?,
                            b'S' => r.say("shim")?,
                            _ => r.put(&[space])?,
                        }
                        if !i.name.is_empty() {
                            r.say(":")?;
                            r.name(i)?;
                        }
                        r.say("#")?;
                        r.number(which)?;
                        r.say("}")?;
                    } else if !i.name.is_empty() {
                        r.say("::")?;
                        r.name(i)?;
                    }
                }
                b'I' => {
                    r.path(in_type, false)?;
                    r.say(if in_type { "<" } else { "::<" })?;
                    r.list(", ", |r| {
                        if r.eat(b'L') {
                            let l = r.base62()?;
                            r.lifetime(l)
                        } else if r.eat(b'K') {
                            r.value()
                        } else {
                            r.ty()
                        }
                    })?;
                    if open {
                        return Some(true);
                    }
                    r.say(">")?;
                }
                b'B' => {
                    let mut left = false;
                    r.back(|r| r.path(in_type, open).map(|l| left = l))?;
                    return Some(left);
                }
                _ => return None,
            }
            Some(false)
        })
    }
    /// Where an impl stands: read, not printed.
    fn impl_path(&mut self, in_type: bool) -> Option<()> {
        self.quiet(|r| {
            r.optional62(b's')?;
            r.path(in_type, false).map(drop)
        })
    }
    /// Members up to `E`; how many.
    fn list(&mut self, between: &str, f: impl Fn(&mut Self) -> Option<()>) -> Option<usize> {
        let mut n = 0;
        while !self.eat(b'E') {
            self.step(1)?;
            if n > 0 {
                self.say(between)?;
            }
            f(self)?;
            n += 1;
        }
        Some(n)
    }
    /// What stands at an earlier place of the name. Not followed where nothing is printed, so that costs nothing twice.
    fn back(&mut self, f: impl FnOnce(&mut Self) -> Option<()>) -> Option<()> {
        let to = usize::try_from(self.base62()?).ok().filter(|&to| to < self.at)?;
        if self.print {
            let was = core::mem::replace(&mut self.at, to);
            f(self)?;
            self.at = was;
        }
        Some(())
    }
    fn ty(&mut self) -> Option<()> {
        self.nested(|r| {
            let from = r.at;
            let tag = r.next()?;
            if let Some(name) = basic(tag) {
                return r.say(name);
            }
            match tag {
                b'A' => {
                    r.say("[")?;
                    r.ty()?;
                    r.say("; ")?;
                    r.value()?;
                    r.say("]")
                }
                b'S' => {
                    r.say("[")?;
                    r.ty()?;
                    r.say("]")
                }
                b'T' => {
                    r.say("(")?;
                    let n = r.list(", ", Self::ty)?;
                    r.say(if n == 1 { ",)" } else { ")" })
                }
                b'R' | b'Q' => {
                    r.say("&")?;
                    if r.eat(b'L') {
                        let l = r.base62()?;
                        if l > 0 {
                            r.lifetime(l)?;
                            r.say(" ")?;
                        }
                    }
                    if tag == b'Q' {
                        r.say("mut ")?;
                    }
                    r.ty()
                }
                b'P' => {
                    r.say("*const ")?;
                    r.ty()
                }
                b'O' => {
                    r.say("*mut ")?;
                    r.ty()
                }
                b'F' => r.binder(Self::function),
                b'D' => {
                    r.say("dyn ")?;
                    r.binder(|r| r.list(" + ", Self::dyn_trait).map(drop))?;
                    if !r.eat(b'L') {
                        return None;
                    }
                    let l = r.base62()?;
                    if l > 0 {
                        r.say(" + ")?;
                        r.lifetime(l)?;
                    }
                    Some(())
                }
                b'B' => r.back(Self::ty),
                _ => {
                    r.at = from;
                    r.path(true, false).map(drop)
                }
            }
        })
    }
    /// `for<'a, …> ` if there is one, then what it holds for.
    fn binder(&mut self, f: impl FnOnce(&mut Self) -> Option<()>) -> Option<()> {
        let (n, was) = (self.optional62(b'G')?, self.bound);
        if n > 0 {
            // A whole name uses every lifetime it binds, so there cannot be more of them than letters.
            if was.checked_add(n)? >= self.input.len() as u64 {
                return None;
            }
            self.say("for<")?;
            for i in 0..n {
                self.step(1)?;
                self.bound += 1;
                if i > 0 {
                    self.say(", ")?;
                }
                self.lifetime(1)?;
            }
            self.say("> ")?;
        }
        f(self)?;
        self.bound = was;
        Some(())
    }
    fn function(&mut self) -> Option<()> {
        if self.eat(b'U') {
            self.say("unsafe ")?;
        }
        if self.eat(b'K') {
            self.say("extern \"")?;
            if self.eat(b'C') {
                self.say("C")?;
            } else {
                let abi = self.ident().filter(|i| !i.punycode)?;
                for &c in abi.name {
                    self.put(&[if c == b'_' { b'-' } else { c }])?;
                }
            }
            self.say("\" ")?;
        }
        self.say("fn(")?;
        self.list(", ", Self::ty)?;
        self.say(")")?;
        if self.eat(b'u') {
            return Some(()); // nothing given back
        }
        self.say(" -> ")?;
        self.ty()
    }
    fn dyn_trait(&mut self) -> Option<()> {
        let mut open = self.path(true, true)?;
        while self.eat(b'p') {
            self.step(1)?;
            self.say(if open { ", " } else { "<" })?;
            open = true;
            let i = self.ident()?;
            self.put(i.name)?;
            self.say(" = ")?;
            self.ty()?;
        }
        if open { self.say(">") } else { Some(()) }
    }
    fn value(&mut self) -> Option<()> {
        self.nested(|r| match r.next()? {
            b'p' => r.say("_"),
            b'a' | b's' | b'l' | b'x' | b'n' | b'i' | b'h' | b't' | b'm' | b'y' | b'o' | b'j' => {
                if r.eat(b'n') {
                    r.say("-")?;
                }
                let (digits, n) = r.hex()?;
                if digits.len() <= 16 {
                    return r.number(n);
                }
                r.say("0x")?;
                r.put(digits)
            }
            b'b' => match r.hex()?.0 {
                b"0" => r.say("false"),
                b"1" => r.say("true"),
                _ => None,
            },
            b'c' => {
                let (digits, n) = r.hex()?;
                if digits.len() > 6 {
                    return None;
                }
                r.say("'")?;
                match n as u8 {
                    _ if !(0x20..0x7F).contains(&n) && ![9, 10, 13].contains(&n) => {
                        r.say("\\u{")?;
                        r.put(digits)?;
                        r.say("}")?;
                    }
                    b'\t' => r.say("\\t")?,
                    b'\r' => r.say("\\r")?,
                    b'\n' => r.say("\\n")?,
                    b'\\' => r.say("\\\\")?,
                    b'\'' => r.say("\\'")?,
                    c => r.put(&[c])?,
                }
                r.say("'")
            }
            b'B' => r.back(Self::value),
            _ => None,
        })
    }

    /// `_ZN`, names with their lengths, `E`, and at most a suffix. Anything else is C++'s.
    fn older(&mut self) -> Option<()> {
        let mut n = 0;
        while !self.eat(b'E') {
            self.step(1)?;
            let len = self.decimal().filter(|&l| l > 0)?;
            // `_GLOBAL__N_1` is C++'s namespace without a name.
            let s = self.take(len).filter(|s| !s.starts_with(b"_GLOBAL__N"))?;
            if n > 0 {
                self.say("::")?;
            }
            self.put(s)?;
            n += 1;
        }
        let rest = &self.input[self.at..];
        if n == 0 || rest.first().is_some_and(|&c| c != b'.') {
            return None;
        }
        self.suffix(rest)
    }
}
