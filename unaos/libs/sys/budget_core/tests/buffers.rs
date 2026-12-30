// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! GATE-BUFFERS (LEDGER SR10643, SR10648): the rule beside the meter, over every crate under unaos/libs that links this one.
//! `unaos/scripts/buffers-check.sh` builds this file alone and runs it for `./arroyo gates`, with what a rise of a number needs.

use std::{fs, path::{Path, PathBuf}};

/// The rule beside the meter (the crate's own words). A crate that has more to do says how many lines it still has,
/// in a line of its Cargo.toml, `# budget_core: open 9`. The number is exact: a line more is red, and so is a line
/// fewer until the number says so (C55). `unaos/scripts/buffers-check.sh` runs this test for `./arroyo gates`.
#[test]
fn buffers_beside_the_meter_say_their_bound() {
    let within = |d: &Path| -> Vec<PathBuf> { fs::read_dir(d).map(|r| r.filter_map(|e| Some(e.ok()?.path())).collect()).unwrap_or_default() };
    let (mut names, mut over) = (Vec::new(), Vec::new());
    let libs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut dirs = vec![libs.clone()];
    while let Some(krate) = dirs.pop() {
        let Ok(toml) = fs::read_to_string(krate.join("Cargo.toml")) else {
            dirs.extend(within(&krate).into_iter().filter(|p| p.is_dir() && !p.ends_with("target")));
            continue;
        };
        let name = krate.file_name().unwrap().to_string_lossy().into_owned();
        let open = toml.lines().find_map(|l| l.strip_prefix("# budget_core: open ")?.trim().parse::<usize>().ok());
        // or the crate comes by another (hevc_core's by h264_core) and says so
        if !links(&toml, "budget_core") && open.is_none() {
            continue;
        }
        names.push(name.clone());
        let (mut found, mut todo): (Vec<String>, _) = (Vec::new(), within(&krate.join("src")));
        while let Some(p) = todo.pop() {
            if p.is_dir() {
                todo.extend(within(&p));
            } else if p.extension().is_some_and(|e| e == "rs") && !p.ends_with("tests.rs") {
                let text = fs::read_to_string(&p).unwrap();
                found.extend(unsaid(&text).into_iter().map(|i| format!("{}:{}: {}", p.display(), i + 1, text.lines().nth(i).unwrap_or("").trim())));
            }
        }
        let may = open.unwrap_or(0);
        println!("{name}: {} of {may} lines without a bound", found.len());
        if found.len() < may {
            over.push(format!("{name}: {} lines are open and its Cargo.toml says {may}: write `# budget_core: open {}`", found.len(), found.len()));
        } else if found.len() > may {
            over.push(format!("{name}: {} lines are open and its Cargo.toml says {may}:", found.len()));
            over.extend(found);
        }
    }
    // the others that hold a decoder, or what holds one: named, so nobody takes them for read
    let (mut unread, mut dirs) = (Vec::new(), vec![libs.join("../..")]);
    while let Some(d) = dirs.pop() {
        let toml = fs::read_to_string(d.join("Cargo.toml")).unwrap_or_default();
        if !toml.contains("[package]") {
            dirs.extend(within(&d).into_iter().filter(|p| p.is_dir() && !p.is_symlink() && !p.ends_with("target") && !p.ends_with(".git")));
        } else if names.iter().map(|n| n.as_str()).chain(["budget_core", "pixel_core"]).any(|n| links(&toml, n)) {
            unread.extend(d.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !names.contains(n)));
        }
    }
    unread.sort();
    println!("not read, and they link a decoder, pixel_core or budget_core: {}", unread.join(" "));
    assert!(names.len() >= 5, "only {names:?} read");
    assert!(over.is_empty(), "say `// bounded: <by what>`, or ask the meter:\n{}", over.join("\n"));
}

/// Is `krate` in `toml` as a dependency of what the crate ships, in any of the ways to write one?
fn links(toml: &str, krate: &str) -> bool {
    let mut ships = false;
    toml.lines().map(str::trim).any(|l| {
        if let Some(h) = l.strip_prefix('[') {
            let h = h.split(']').next().unwrap_or("");
            let own = |h: &str| h == "dependencies" || h.ends_with(".dependencies");
            ships = own(h) || h.rsplit_once('.').is_some_and(|(h, _)| own(h));
            return ships && h.strip_suffix(krate).is_some_and(|h| h.ends_with("dependencies."));
        }
        let key = l.split(['=', '.']).next().unwrap_or("").trim().trim_matches('"');
        ships && !l.starts_with('#') && (key == krate || l.replace(' ', "").contains(&format!("package=\"{krate}\"")))
    })
}

/// What makes or grows a buffer. `+=` with a borrow or a literal (blank by then) after it is a `String`'s.
const MAKES: &[&str] = &[
    "vec!", "format!", "write!(", "writeln!(", "with_capacity(", ".to_vec()", ".into_vec()", ".to_string()", ".to_owned()", ".into_owned()", ".into()",
    ".clone()", ".cloned()", ".clone_from(", ".clone_into(", ".collect(", ".collect::<", ".unzip(", ".unzip::<", ".partition(", ".partition::<",
    ".resize(", ".resize_with(", ".extend(", ".extend_from_slice(", ".extend_from_within(", ".append(", ".push(", ".push_str(", ".push_back(",
    ".push_front(", ".insert(", ".insert_str(", ".entry(", ".reserve(", ".reserve_exact(", ".try_reserve(", ".try_reserve_exact(", ".split_off(", ".splice(",
    ".concat()", ".join(", ".repeat(", ".replace(", ".replacen(", ".to_uppercase()", ".to_lowercase()", ".to_ascii_uppercase()", ".to_ascii_lowercase()",
    ".into_boxed_slice(", "::from_iter(", "String::from(", "Vec::from(", "Box::new(", "Box::from(", "Rc::new(", "Rc::from(", "Arc::new(", "Arc::from(",
    "Box::default(", "Rc::default(", "Arc::default(", "::new_uninit", "::new_zeroed", "::make_mut(", "+= &", "+=  ",
    // a method by its type's name: called so, or handed on (`.map(Vec::clone)`)
    "Vec::push", "Vec::append", "Vec::extend", "Vec::insert", "Vec::resize", "Vec::reserve", "VecDeque::push", "String::push", "String::insert", "String::extend",
    "::clone(", "::clone)", "::clone,", "::to_vec", "::to_owned", "::to_string", "::into)", "::into(", "Vec::from)", "String::from)", "Box::new)", "Rc::new)", "Arc::new)",
];

/// The lines (from 0) of what `text` ships that make or grow a buffer, do not ask a meter, and do not say their bound.
fn unsaid(text: &str) -> Vec<usize> {
    let code = shipped(text);
    let word = |l: &str, w: &str| l.strip_suffix(w).is_some_and(|b| !b.ends_with(|c: char| c.is_alphanumeric() || c == '_'));
    // the meter's own two of those names take the list first; `a.append(&mut b)` is `Vec`'s (C55). And a line written to
    // the formatter of a `Display` is its caller's.
    let asks = |l: &str, at: usize, m: &str| match m {
        ".push(" | ".append(" => l[at + m.len()..].starts_with("&mut ") && (word(&l[..at], "m") || word(&l[..at], "meter")),
        "write!(" | "writeln!(" => l[at + m.len()..].starts_with("f,"),
        _ => false,
    };
    let makes = |l: &str| MAKES.iter().any(|m| l.match_indices(m).any(|(at, _)| !asks(l, at, m)));
    // some word after the colon (C68)
    let says = |l: &str| l.split_once("// bounded: ").is_some_and(|(_, w)| w.contains(char::is_alphanumeric));
    code.lines().zip(text.lines()).enumerate().filter(|(_, (c, l))| makes(c) && !says(l)).map(|(i, _)| i).collect()
}

/// `text` with its comments, its strings and every item under `#[cfg(test)]` or `#[cfg(all(test, ..` blank, line for line.
fn shipped(text: &str) -> String {
    let t = text.as_bytes();
    let mut o = t.to_vec();
    let blank = |o: &mut Vec<u8>, a: usize, b: usize| o[a..b].iter_mut().filter(|c| **c != b'\n').for_each(|c| *c = b' ');
    let find = |from: usize, what: &str| text.as_bytes()[from..].windows(what.len()).position(|w| w == what.as_bytes()).map_or(t.len(), |n| from + n);
    let mut i = 0;
    while i < t.len() {
        let rest = &t[i..];
        let word = i > 0 && (t[i - 1].is_ascii_alphanumeric() || t[i - 1] == b'_') && t[i - 1] != b'b';
        let hashes = rest.iter().skip(1).take_while(|c| **c == b'#').count();
        let end = if rest.starts_with(b"//") {
            find(i, "\n")
        } else if rest.starts_with(b"/*") {
            let (mut deep, mut j) = (1, i + 2);
            while j < t.len() && deep > 0 {
                match &t[j..t.len().min(j + 2)] {
                    b"/*" => (deep, j) = (deep + 1, j + 2),
                    b"*/" => (deep, j) = (deep - 1, j + 2),
                    _ => j += 1,
                }
            }
            j
        } else if rest[0] == b'r' && !word && rest.get(1 + hashes) == Some(&b'"') {
            let close = format!("\"{}", "#".repeat(hashes));
            find(i + hashes + 2, &close) + close.len()
        } else if rest[0] == b'"' {
            let mut j = i + 1;
            while j < t.len() && t[j] != b'"' {
                j += if t[j] == b'\\' { 2 } else { 1 };
            }
            j + 1
        } else if rest.starts_with(b"'\\") {
            find(i + 3, "'") + 1
        } else if rest[0] == b'\'' {
            // a character, or a lifetime: a character ends with its quote
            let n = text[i + 1..].chars().next().map_or(1, char::len_utf8);
            if rest.get(1 + n) == Some(&b'\'') { i + n + 2 } else { i + 1 }
        } else {
            i += 1;
            continue;
        };
        let end = end.min(t.len());
        blank(&mut o, i, end);
        i = end;
    }
    let mut at = 0;
    while at < o.len() {
        if !(o[at..].starts_with(b"#[cfg(test)]") || o[at..].starts_with(b"#[cfg(all(test")) {
            at += 1;
            continue;
        }
        // to the end of the item: its `;` or `,`, or the brace that closes it
        let (mut deep, mut j) = (0, at);
        while j < o.len() {
            match o[j] {
                b'(' | b'[' | b'{' => deep += 1,
                b')' | b']' | b'}' => deep -= 1,
                _ => {}
            }
            j += 1;
            if deep < 0 || deep == 0 && matches!(o[j - 1], b'}' | b';' | b',') {
                break;
            }
        }
        blank(&mut o, at, j);
        at = j;
    }
    String::from_utf8_lossy(&o).into_owned()
}

/// C45: the gate itself, on a source with everything it once missed.
#[test]
fn the_gate_reads_all_that_ships() {
    let src = "\
#[cfg(test)]
use x::y;
fn a() { v.resize(9, 0); }
#[cfg(all(test, unix))]
mod t { fn b() { vec![\"}\"] } }
fn c(m: &M) { m.push(&mut v, 1)?; v.push(1); }
fn d<'a>(x: &'a str) { x.to_string() } // vec![
/* vec![ /* .clone() */ */ const E: &str = r#\"format!(\"\"#;
fn f() { g().collect::<Result<Vec<_>, _>>() }
fn h() { ('\\'', '\"', b.clone()) } // bounded: so
fn i() { ('\\'', '\"', b.clone()) }
fn j() { Box::new(format!(\"{}\", 1)) }
";
    assert_eq!(unsaid(src), [2, 5, 6, 8, 10, 11]);
    // C55: each of these is a line of its own
    let grows = "all.append(&mut row)|sum.push(&mut x)|a.get(1).cloned()|i.unzip()|i.partition(f)|s.replace(a, b)|let s: String = t.into()|s.to_uppercase()\
        |write!(s, \"{x}\")|s += &t|s += \"t\"|Vec::push(&mut v, x)|i.map(Vec::clone)|Rc::make_mut(&mut r)|Arc::make_mut(&mut r)|Box::<[u8]>::new_uninit_slice(n)\
        |i.map(ToOwned::to_owned)|i.map(Into::into)|v.try_reserve(n)";
    for l in grows.split('|') {
        assert_eq!(unsaid(l), [0], "{l}");
    }
    for l in ["m.append(&mut a, &b)", "self.m.push(&mut a, 1)", "self.meter.push(&mut a, 1)", "write!(f, \"x\")", "n += 1", "core::mem::replace(&mut a, b)"] {
        assert!(unsaid(l).is_empty(), "{l}");
    }
    for t in ["[dependencies]\nbudget_core = { path = \"x\" }", "[dependencies.budget_core]\npath = \"x\"", "[dev-dependencies]\na = \"1\"\n[dependencies]\nbudget_core.path = \"x\"",
        "[target.'cfg(unix)'.dependencies]\nbudget_core = { path = \"x\" }", "[dependencies]\nmeter = { package = \"budget_core\", path = \"x\" }"] {
        assert!(links(t, "budget_core"), "{t}");
    }
    for t in ["[dev-dependencies]\nbudget_core = { path = \"x\" }", "[dev-dependencies.budget_core]\npath = \"x\"", "[package]\nname = \"budget_core\"", "[dependencies]\n# budget_core = 1"] {
        assert!(!links(t, "budget_core"), "{t}");
    }
}
