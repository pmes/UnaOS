// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFNAMES (LEDGER SR2184): the names as `llvm-nm -C` writes them, from its committed answers and from the tool itself.
use demangle_core::{Limits, demangle};
use std::path::PathBuf;
use std::process::Command;

const ROOM: Limits = Limits { depth: 500, steps: 1 << 20 };
const EDGE: &str = include_str!("edge.tsv");
const ARCHIVES: &str = include_str!("archives.tsv");

/// Names llvm-nm reads and this core leaves as they stand: C++, D and MSVC.
const NOT_OURS: [&str; 12] = [
    "_Z3fooiPKc",
    "_ZNSt6vectorIiSaIiEE9push_backERKi",
    "_ZN3foo3barEv",
    "_ZTV4Base",
    "_ZN9wikipedia7article8print_toERSo",
    "_Dmain",
    "?foo@@YAXXZ",
    "_ZN12_GLOBAL__N_13fooE",
    "_ZN1aE1b",
    "_ZNK3foo3barE",
    "___ZN3fooE",
    "_ZN3fooC1E",
];

fn rows(t: &str) -> Vec<(&str, &str)> {
    t.lines().filter(|l| !l.starts_with("# ")).map(|l| l.split_once('\t').expect(l)).collect()
}

/// How many were compared, and the most steps, depth and bytes one took.
fn all_as_llvm(rows: &[(&str, &str)]) -> (usize, u32, u32, usize) {
    let mut buf = vec![0u8; 1 << 20];
    let (mut most, mut wrong) = ((rows.len(), 0, 0, 0), Vec::new());
    for &(name, want) in rows {
        let got = demangle(name.as_bytes(), ROOM, &mut buf);
        if let Some(n) = &got {
            most = (most.0, most.1.max(n.steps), most.2.max(n.depth), most.3.max(n.text.len()));
        }
        let foreign = NOT_OURS.contains(&name) && got.is_none() && want != name;
        if !foreign && got.map_or(name, |n| n.text) != want {
            wrong.push(format!("{name}\n  ours {}\n  llvm {want}", got.map_or("as it stands", |n| n.text)));
        }
    }
    assert!(wrong.is_empty(), "{} differ:\n{}", wrong.len(), wrong.join("\n"));
    most
}

#[test]
fn names_read_as_llvm_nm_wrote_them() {
    let (e, a) = (rows(EDGE), rows(ARCHIVES));
    assert!(NOT_OURS.iter().all(|n| e.iter().any(|(name, _)| name == n)));
    println!("by hand {:?}, archives {:?} (names, steps, depth, bytes)", all_as_llvm(&e), all_as_llvm(&a));
}

/// llvm-nm of the toolchain this test was built with, and the folder of its archives.
fn tool() -> Option<(PathBuf, PathBuf)> {
    let say = |a: &[&str]| Command::new("rustc").args(a).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    let host = say(&["-vV"])?.lines().find_map(|l| l.strip_prefix("host: ").map(String::from))?;
    let at = PathBuf::from(say(&["--print", "sysroot"])?.trim()).join("lib/rustlib").join(host);
    Some((at.join("bin/llvm-nm"), at.join("lib"))).filter(|(nm, _)| nm.is_file())
}

fn ask(nm: &PathBuf, file: &PathBuf) -> Vec<(String, String)> {
    let list = |more: &[&str]| {
        let o = Command::new(nm).args(["-p", "-j"]).args(more).arg(file).output().unwrap();
        String::from_utf8(o.stdout).unwrap().lines().map(String::from).collect::<Vec<_>>()
    };
    let (raw, read) = (list(&[]), list(&["-C"]));
    assert_eq!(raw.len(), read.len());
    raw.into_iter().zip(read).filter(|(r, _)| !r.is_empty()).collect()
}

/// The tool of today gives the committed answers, and agrees with us on every symbol of its own archives.
#[test]
fn the_tool_itself_agrees() {
    let Some((nm, lib)) = tool() else { return test_fetch::skipped("no llvm-nm in this toolchain (component llvm-tools)") };
    let dir = std::env::temp_dir().join(format!("selfnames-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (src, obj) = (dir.join("names.rs"), dir.join("names.o"));
    let e = rows(EDGE);
    let asm: String = e.iter().map(|(n, _)| format!(".globl \"{n}\"\n\"{n}\": .byte 1\n")).collect();
    std::fs::write(&src, format!("core::arch::global_asm!(r##\"\n.text\n{asm}\"##);")).unwrap();
    let o = Command::new("rustc").args(["--crate-type", "lib", "--emit", "obj", "-o"]).args([&obj, &src]).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let now = ask(&nm, &obj);
    std::fs::remove_dir_all(&dir).unwrap();
    for (name, want) in &e {
        assert!(now.iter().any(|(n, w)| n == name && w == want), "{name}: the tool no longer answers {want}");
    }
    let mut all = Vec::new();
    for f in std::fs::read_dir(lib).unwrap().map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "rlib")) {
        all.extend(ask(&nm, &f));
    }
    all.sort();
    all.dedup();
    let pairs: Vec<_> = all.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    assert!(pairs.len() > 1000 && rows(ARCHIVES).iter().all(|r| pairs.contains(r)));
    println!("archives {:?} (names, steps, depth, bytes)", all_as_llvm(&pairs));
}

#[path = "../../../test_fetch.rs"]
mod test_fetch;
