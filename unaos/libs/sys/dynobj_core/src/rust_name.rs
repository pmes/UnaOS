//! The names that rustc gives to symbols, as they are in the source. The form is that of RFC 2603,
//! "v0". Where a name can be written in more than one way, this is the way of LLVM's tools.
use alloc::borrow::Cow;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// How deep types may be in each other, so that a made-up name cannot use up the stack.
const MAX_DEPTH: usize = 500;

/// The name in the source, or `symbol` itself if it is not one of rustc's or not a right one.
pub fn demangle(symbol: &str) -> Cow<'_, str> {
    let (dot, name) = symbol.strip_prefix('.').map_or(("", symbol), |rest| (".", rest));
    match read(name) {
        Some(found) if dot.is_empty() => found.into(),
        Some(found) => format!("{dot}{found}").into(),
        // Some systems put a _ before every symbol.
        None => symbol.strip_prefix('_').and_then(read).map_or(symbol.into(), Cow::from),
    }
}

fn read(symbol: &str) -> Option<String> {
    let name = symbol.strip_prefix("_R")?;
    let (name, suffix) = name.split_at(name.find('.').unwrap_or(name.len()));
    let mut reader =
        Reader { name: name.as_bytes(), at: 0, depth: 0, lifetimes: 0, quiet: false, out: String::new() };
    reader.path(false, false)?;
    if reader.at < name.len() {
        // The crate that a generic function was made for.
        reader.quietly(|r| r.path(false, false))?;
    }
    if reader.at < name.len() {
        return None;
    }
    if !suffix.is_empty() {
        // LLVM made it out of the function: `.cold`, `.llvm.1234`.
        reader.out.push_str(&format!(" ({suffix})"));
    }
    Some(reader.out)
}

struct Reader<'a> {
    name: &'a [u8],
    at: usize,
    depth: usize,
    /// How many `for<'a>` are around this place.
    lifetimes: u64,
    /// Read, but do not write.
    quiet: bool,
    out: String,
}

/// `None` is a name that breaks the rules.
impl<'a> Reader<'a> {
    fn next(&mut self) -> Option<u8> {
        let b = *self.name.get(self.at)?;
        self.at += 1;
        Some(b)
    }

    fn skip(&mut self, wanted: u8) -> bool {
        let there = self.name.get(self.at) == Some(&wanted);
        self.at += usize::from(there);
        there
    }

    fn write(&mut self, text: &str) {
        if !self.quiet {
            self.out.push_str(text);
        }
    }

    fn quietly<T>(&mut self, what: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let before = core::mem::replace(&mut self.quiet, true);
        let result = what(self);
        self.quiet = before;
        result
    }

    fn deeper<T>(&mut self, what: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        if self.depth >= MAX_DEPTH {
            return None;
        }
        self.depth += 1;
        let result = what(self);
        self.depth -= 1;
        result
    }

    /// Something that is written earlier in the name. Reading it again is of use only for writing.
    fn earlier<T: Default>(&mut self, what: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let place = usize::try_from(self.base62()?).ok().filter(|&place| place < self.at)?;
        if self.quiet {
            return Some(T::default());
        }
        let after = core::mem::replace(&mut self.at, place);
        let result = what(self);
        self.at = after;
        result
    }

    /// A list up to an `E`, with `between` between its parts. Answers how many there were.
    fn list(&mut self, between: &str, mut part: impl FnMut(&mut Self) -> Option<()>) -> Option<usize> {
        let mut count = 0;
        while !self.skip(b'E') {
            if count > 0 {
                self.write(between);
            }
            part(self)?;
            count += 1;
        }
        Some(count)
    }

    /// `_` is 0, `0_` is 1 and so on.
    fn base62(&mut self) -> Option<u64> {
        let mut value = 0u64;
        if self.skip(b'_') {
            return Some(0);
        }
        loop {
            let digit = match self.next()? {
                b'_' => return value.checked_add(1),
                b @ b'0'..=b'9' => b - b'0',
                b @ b'a'..=b'z' => b - b'a' + 10,
                b @ b'A'..=b'Z' => b - b'A' + 36,
                _ => return None,
            };
            value = value.checked_mul(62)?.checked_add(digit.into())?;
        }
    }

    /// 0 without the mark, else one more than the number after it.
    fn marked(&mut self, mark: u8) -> Option<u64> {
        if self.skip(mark) { self.base62()?.checked_add(1) } else { Some(0) }
    }

    fn decimal(&mut self) -> Option<u64> {
        let first = *self.name.get(self.at)?;
        if !first.is_ascii_digit() || self.skip(b'0') {
            return (first == b'0').then_some(0);
        }
        let mut value = 0u64;
        while let Some(b @ b'0'..=b'9') = self.name.get(self.at) {
            value = value.checked_mul(10)?.checked_add((b - b'0').into())?;
            self.at += 1;
        }
        Some(value)
    }

    /// The digits, with no zeros before them.
    fn hex(&mut self) -> Option<&'a str> {
        let start = self.at;
        if self.skip(b'0') {
            return self.skip(b'_').then_some("0");
        }
        while let Some(b'0'..=b'9' | b'a'..=b'f') = self.name.get(self.at) {
            self.at += 1;
        }
        let digits = core::str::from_utf8(&self.name[start..self.at]).ok()?;
        (self.skip(b'_') && !digits.is_empty()).then_some(digits)
    }

    /// The letters of one name, and whether they stand for others.
    fn letters(&mut self) -> Option<(&'a str, bool)> {
        let punycode = self.skip(b'u');
        let len = usize::try_from(self.decimal()?).ok()?;
        // Only there if the name starts with a digit or with another _.
        self.skip(b'_');
        let letters = self.name.get(self.at..)?.get(..len)?;
        self.at += len;
        let right = letters.iter().all(|&b| b.is_ascii_alphanumeric() || b == b'_');
        right.then(|| core::str::from_utf8(letters).ok().map(|l| (l, punycode)))?
    }

    fn write_letters(&mut self, (letters, punycode): (&str, bool)) -> Option<()> {
        if self.quiet {
            return Some(());
        }
        if punycode {
            self.out.extend(punycode_letters(letters)?);
        } else {
            self.out.push_str(letters);
        }
        Some(())
    }

    /// A name with everything before it. With `open`, the last `>` is left to the caller if the
    /// answer is that there is to be one.
    fn path(&mut self, in_type: bool, open: bool) -> Option<bool> {
        self.deeper(|r| r.path_here(in_type, open))
    }

    fn path_here(&mut self, in_type: bool, open: bool) -> Option<bool> {
        match self.next()? {
            b'C' => {
                self.marked(b's')?;
                let name = self.letters()?;
                self.write_letters(name)?;
            }
            kind @ (b'M' | b'X' | b'Y') => {
                if kind != b'Y' {
                    // Where the `impl` is. It says nothing that the type does not.
                    self.quietly(|r| {
                        r.marked(b's')?;
                        r.path(in_type, false)
                    })?;
                }
                self.write("<");
                self.a_type()?;
                if kind != b'M' {
                    self.write(" as ");
                    self.path(true, false)?;
                }
                self.write(">");
            }
            b'N' => {
                let space = self.next().filter(u8::is_ascii_alphabetic)?;
                self.path(in_type, false)?;
                let number = self.marked(b's')?;
                let name = self.letters()?;
                if space.is_ascii_uppercase() {
                    self.write("::{");
                    match space {
                        b'C' => self.write("closure"),
                        b'S' => self.write("shim"),
                        _ => self.write(char::from(space).encode_utf8(&mut [0; 4])),
                    }
                    if !name.0.is_empty() {
                        self.write(":");
                        self.write_letters(name)?;
                    }
                    self.write(&format!("#{number}}}"));
                } else if !name.0.is_empty() {
                    self.write("::");
                    self.write_letters(name)?;
                }
            }
            b'I' => {
                self.path(in_type, false)?;
                self.write(if in_type { "<" } else { "::<" });
                self.list(", ", |r| {
                    if r.skip(b'L') {
                        let lifetime = r.base62()?;
                        r.lifetime(lifetime)
                    } else if r.skip(b'K') {
                        r.constant()
                    } else {
                        r.a_type()
                    }
                })?;
                if open {
                    return Some(true);
                }
                self.write(">");
            }
            b'B' => return self.earlier(|r| r.path(in_type, open)),
            _ => return None,
        }
        Some(false)
    }

    /// A type.
    fn a_type(&mut self) -> Option<()> {
        self.deeper(Self::type_here)
    }

    fn type_here(&mut self) -> Option<()> {
        let kind = self.next()?;
        if let Some(name) = simple(kind) {
            self.write(name);
            return Some(());
        }
        match kind {
            b'A' => {
                self.write("[");
                self.a_type()?;
                self.write("; ");
                self.constant()?;
                self.write("]");
            }
            b'S' => {
                self.write("[");
                self.a_type()?;
                self.write("]");
            }
            b'T' => {
                self.write("(");
                let count = self.list(", ", Self::a_type)?;
                self.write(if count == 1 { ",)" } else { ")" });
            }
            b'R' | b'Q' => {
                self.write("&");
                if self.skip(b'L') {
                    let lifetime = self.base62()?;
                    if lifetime != 0 {
                        self.lifetime(lifetime)?;
                        self.write(" ");
                    }
                }
                self.write(if kind == b'Q' { "mut " } else { "" });
                self.a_type()?;
            }
            b'P' | b'O' => {
                self.write(if kind == b'P' { "*const " } else { "*mut " });
                self.a_type()?;
            }
            b'F' => self.bound(Self::function)?,
            b'D' => {
                self.write("dyn ");
                self.bound(|r| r.list(" + ", Self::dyn_trait).map(drop))?;
                if !self.skip(b'L') {
                    return None;
                }
                let lifetime = self.base62()?;
                if lifetime != 0 {
                    self.write(" + ");
                    self.lifetime(lifetime)?;
                }
            }
            b'B' => self.earlier(Self::a_type)?,
            _ => {
                self.at -= 1;
                self.path(true, false)?;
            }
        }
        Some(())
    }

    /// `for<'a, 'b>`, if there is one, and what it is for.
    fn bound(&mut self, what: impl FnOnce(&mut Self) -> Option<()>) -> Option<()> {
        let outside = self.lifetimes;
        let count = self.marked(b'G')?;
        // Each one is named later, with a letter at least. So a short name cannot make a long text.
        if count != 0 && count >= (self.name.len() as u64).checked_sub(outside)? {
            return None;
        }
        for i in 0..count {
            self.write(if i == 0 { "for<" } else { ", " });
            self.lifetimes += 1;
            self.lifetime(1)?;
        }
        self.write(if count == 0 { "" } else { "> " });
        let result = what(self);
        self.lifetimes = outside;
        result
    }

    fn function(&mut self) -> Option<()> {
        if self.skip(b'U') {
            self.write("unsafe ");
        }
        if self.skip(b'K') {
            let convention = if self.skip(b'C') { ("C", false) } else { self.letters()? };
            if convention.1 {
                return None;
            }
            self.write(&format!("extern \"{}\" ", convention.0.replace('_', "-")));
        }
        self.write("fn(");
        self.list(", ", Self::a_type)?;
        self.write(")");
        if !self.skip(b'u') {
            self.write(" -> ");
            self.a_type()?;
        }
        Some(())
    }

    fn dyn_trait(&mut self) -> Option<()> {
        let mut open = self.path(true, true)?;
        while self.skip(b'p') {
            self.write(if open { ", " } else { "<" });
            open = true;
            let name = self.letters()?;
            self.write(name.0);
            self.write(" = ");
            self.a_type()?;
        }
        self.write(if open { ">" } else { "" });
        Some(())
    }

    /// 0 is one that is not known, 1 that of the nearest `for`, 2 the one outside of it.
    fn lifetime(&mut self, number: u64) -> Option<()> {
        if number == 0 {
            self.write("'_");
            return Some(());
        }
        let depth = self.lifetimes.checked_sub(number)?;
        match u8::try_from(depth) {
            Ok(n @ 0..26) => self.write(&format!("'{}", char::from(b'a' + n))),
            _ => self.write(&format!("'z{}", depth - 25)),
        }
        Some(())
    }

    fn constant(&mut self) -> Option<()> {
        self.deeper(Self::constant_here)
    }

    fn constant_here(&mut self) -> Option<()> {
        match self.next()? {
            b'p' => self.write("_"),
            b'B' => self.earlier(Self::constant)?,
            b'b' => match self.hex()? {
                "0" => self.write("false"),
                "1" => self.write("true"),
                _ => return None,
            },
            b'c' => {
                let digits = self.hex().filter(|d| d.len() <= 6)?;
                match u32::from_str_radix(digits, 16).ok()? {
                    0x9 => self.write("'\\t'"),
                    0xd => self.write("'\\r'"),
                    0xa => self.write("'\\n'"),
                    0x5c => self.write("'\\\\'"),
                    0x27 => self.write("'\\''"),
                    n @ 0x20..=0x7e => self.write(&format!("'{}'", char::from(n as u8))),
                    _ => self.write(&format!("'\\u{{{digits}}}'")),
                }
            }
            b'a' | b's' | b'l' | b'x' | b'n' | b'i' | b'h' | b't' | b'm' | b'y' | b'o' | b'j' => {
                if self.skip(b'n') {
                    self.write("-");
                }
                let digits = self.hex()?;
                match u64::from_str_radix(digits, 16) {
                    Ok(n) => self.write(&format!("{n}")),
                    Err(_) => self.write(&format!("0x{digits}")),
                }
            }
            _ => return None,
        }
        Some(())
    }
}

fn simple(kind: u8) -> Option<&'static str> {
    Some(match kind {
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

/// Any letters, written with those of ASCII: RFC 3492, with `_` for its `-`.
fn punycode_letters(text: &str) -> Option<Vec<char>> {
    const BASE: u32 = 36;
    let (plain, rest) = text.rsplit_once('_').unwrap_or(("", text));
    let mut letters: Vec<char> = plain.chars().collect();
    let mut rest = rest.bytes();
    let (mut letter, mut place, mut bias, mut damp) = (0x80u32, 0u32, 72u32, 700u32);
    while rest.len() > 0 {
        let start = place;
        let mut weight = 1u32;
        for k in (BASE..).step_by(BASE as usize) {
            let digit = match rest.next()? {
                b @ b'a'..=b'z' => b - b'a',
                b @ b'0'..=b'9' => b - b'0' + 26,
                _ => return None,
            };
            let digit = u32::from(digit);
            place = place.checked_add(digit.checked_mul(weight)?)?;
            let threshold = k.saturating_sub(bias).clamp(1, 26);
            if digit < threshold {
                break;
            }
            weight = weight.checked_mul(BASE - threshold)?;
        }
        let count = letters.len() as u32 + 1;
        let mut step = (place - start) / damp;
        step += step / count;
        damp = 2;
        bias = 0;
        while step > (BASE - 1) * 26 / 2 {
            step /= BASE - 1;
            bias += BASE;
        }
        bias += BASE * step / (step + 38);
        letter = letter.checked_add(place / count)?;
        place %= count;
        letters.insert(place as usize, char::from_u32(letter)?);
        place += 1;
    }
    Some(letters)
}
