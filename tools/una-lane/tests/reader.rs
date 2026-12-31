// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The reader over this tree's linuxabi, and over changed copies of it.

use std::path::{Path, PathBuf};
use una_lane::names;
use una_lane::read::{Kind, table};

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn crates() -> PathBuf {
    manifest().join("../../unaos/crates").canonicalize().unwrap()
}

fn hand() -> String {
    std::fs::read_to_string(manifest().join("hand.tsv")).unwrap()
}

const ABI: &str = "kernel/src/arch/x86_64/linuxabi";

/// A copy of all the reader reads, with `(file, from, to)` replaced in it.
fn changed(name: &str, edits: &[(&str, &str, &str)]) -> PathBuf {
    let to = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("reader-{name}"));
    let _ = std::fs::remove_dir_all(&to);
    let mut files: Vec<String> = std::fs::read_dir(crates().join(ABI)).unwrap().flatten().map(|e| format!("{ABI}/{}", e.file_name().to_string_lossy())).collect();
    files.extend(["kernel/src/shell.rs", "kernel/src/fs/vfs.rs", "kernel/src/fs/bootdisk.rs", "una-abi/src/lib.rs"].map(String::from));
    for f in files {
        let mut b = std::fs::read_to_string(crates().join(&f)).unwrap();
        for (_, from, with) in edits.iter().filter(|e| f == format!("{ABI}/{}", e.0)) {
            assert!(b.contains(from), "{f} has no {from:?}: this test's edit is stale");
            b = b.replacen(from, with, 1);
        }
        let p = to.join(&f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b).unwrap();
    }
    to.join(ABI)
}

#[test]
fn the_tree_is_understood_whole() {
    let t = table(&crates().join(ABI), &hand()).unwrap_or_else(|p| panic!("{} places:\n{}", p.len(), p.join("\n")));
    assert!(t.acts.len() > 100, "{}", t.acts.len());
    // figures a person can read in the source
    assert_eq!((t.limits.fds, t.limits.rw_clamp, t.limits.window_hi), (256, 1 << 20, 64 << 20));
    assert_eq!(t.sub_default[&16].0, -25);
    assert_eq!(t.sub_default[&72].0, -22);
    assert_eq!(t.uname[0], "Linux");
    assert_eq!(t.special, ["/proc/self/exe"]);
    assert_eq!(t.acts[&24].kind, Kind::Const(0));
    assert!(!t.acts.contains_key(&334), "rseq has an arm that says ENOSYS");
    for (n, e) in &t.acts {
        assert!(*n < 1000 && e.cite.contains(".rs:"), "{n} {e:?}");
    }
    for r in &t.hand {
        let (f, l) = r.cite.rsplit_once(':').unwrap();
        let p = if let Some(o) = f.strip_prefix('^') { crates().join("kernel/src").join(o) } else { crates().join(ABI).join(f) };
        let body = std::fs::read_to_string(p).unwrap();
        let line = body.lines().nth(l.parse::<usize>().unwrap() - 1).unwrap();
        if r.func != "arm" {
            assert!(line.contains(&format!("fn {}", r.func.split('#').next().unwrap())), "{}: {line}", r.cite);
        }
    }
}

/// Every answer that is not Linux's rests on the source: a shape has a line, and a shape's line says so.
#[test]
fn every_shape_is_cited() {
    let t = table(&crates().join(ABI), &hand()).unwrap();
    for (n, e) in &t.acts {
        if let Kind::Shape(s) = &e.kind {
            assert!(!e.note.is_empty(), "{n} {s}");
        }
    }
    let marked: Vec<_> = t.hand.iter().filter(|r| r.basis == "inferred").map(|r| r.keys.as_str()).collect();
    assert_eq!(marked, ["mounts"], "a line is marked as inferred or not, on purpose");
}

#[test]
fn comments_and_moved_lines_do_not_count() {
    let d = changed("comment", &[("sys.rs", "fn do_read(", "// a new remark\n\n\nfn do_read("), ("sys.rs", "let nb = d.nonblock();", "let nb = d.nonblock(); // said again")]);
    let a = table(&crates().join(ABI), &hand()).unwrap();
    let b = table(&d, &hand()).unwrap_or_else(|p| panic!("{}", p.join("\n")));
    assert_eq!(a.acts.len(), b.acts.len());
}

#[test]
fn a_changed_constant_is_simply_read() {
    let d = changed("const", &[("thread.rs", "MAX_THREADS: usize = 12", "MAX_THREADS: usize = 64")]);
    assert_eq!(table(&d, &hand()).unwrap().limits.threads, 64);
}

/// Three things the lane does not know, in one copy: all three are named at once, and nothing else.
#[test]
fn all_that_is_not_understood_is_named_at_once() {
    let d = changed("three", &[
        ("sys3.rs", "332 => statx(p, a),", "332 => statx(p, a),\n        137 => statfs(p, a),"),
        ("sys.rs", "2 => fsize(path) as i64,", "2 => fsize(path) as i64 + 1,"),
        ("sys.rs", "        _ => -EINVAL,\n    }\n}\n\n/// poll revents", "        6 => do_lock(p, fd, arg),\n        _ => -EINVAL,\n    }\n}\n\n/// poll revents"),
    ]);
    let p = table(&d, &hand()).unwrap_err();
    let has = |w: &[&str]| p.iter().any(|l| w.iter().all(|w| l.contains(w)));
    assert!(has(&["sys3.rs:", "call 137 (statfs)"]), "{p:#?}");
    assert!(has(&["fn do_lseek changed", "`8`"]), "{p:#?}");
    assert!(has(&["fcntl", "0x6"]), "{p:#?}");
    // the function that holds the new fcntl arm has changed too, for each line that rests on it
    assert_eq!(p.len(), 5, "{p:#?}");
    // and the binary says the same, with its own exit code
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_una-lane")).args(["table", "--linuxabi"]).arg(&d).output().unwrap();
    assert_eq!(o.status.code(), Some(3));
    let s = String::from_utf8_lossy(&o.stderr);
    assert!(s.contains("holds 5 things") && p.iter().all(|l| s.contains(l.as_str())), "{s}");
    // one pass over hand.tsv cures it
    let mut h = hand();
    for l in &p {
        if let Some((a, b)) = l.split_once('(').and_then(|x| x.1.split_once(')')).and_then(|x| x.0.split_once(" -> ")) {
            h = h.replace(a, b);
        }
    }
    h.push_str("72/6\tlinux\tsys.rs:1\tdo_fcntl\tSAME\t-\tlocks\n137\tlinux\tsys3.rs:1\tstatx\tSTATX\t-\tstatfs\n");
    let of = |k: &str| h.lines().find(|l| l.starts_with(k)).unwrap().split('\t').nth(4).unwrap().to_string();
    let h = h.replace("SAME", &of("72\t")).replace("STATX", &of("332\t"));
    let t = table(&d, &h).unwrap_or_else(|p| panic!("{}", p.join("\n")));
    assert_eq!(t.acts[&137].kind, Kind::Linux);
    assert_eq!(t.sub[&(72, 6)].kind, Kind::Linux);
}

#[test]
fn a_shape_the_reader_cannot_follow_is_named() {
    let d = changed("arm", &[("sys.rs", "24 => 0, // sched_yield", "n if n == 24 => 0,"), ("fd.rs", "/// A fresh pipe:", "pub const RANDOM: &str = \"/dev/urandom\";\n/// A fresh pipe:")]);
    let p = table(&d, &hand()).unwrap_err();
    assert!(p.iter().any(|l| l.contains("an arm of the syscall table the reader does not know: `n if n == 24")), "{p:#?}");
    assert!(p.iter().any(|l| l.contains("/dev/urandom")), "{p:#?}");
}

/// What this tree's copy answers does not move unless its own source or hand.tsv does. Line numbers may.
#[test]
fn this_trees_table_is_the_one_written_down() {
    let t = una_lane::report::table_text(&table(&crates().join(ABI), &hand()).unwrap());
    let bare = |s: &str| {
        let mut o = String::new();
        for p in s.split(".rs:") {
            o.push_str(if o.is_empty() { p } else { p.trim_start_matches(|c: char| c.is_ascii_digit()) });
            o.push_str(".rs:");
        }
        o.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect::<Vec<_>>()
    };
    let (now, then) = (bare(&t), bare(include_str!("ours.table")));
    for (a, b) in now.iter().zip(&then) {
        assert_eq!(a, b, "write tests/ours.table anew (una-lane table) if this was meant");
    }
    assert_eq!(now.len(), then.len());
}

const FCNTL: (&str, &str, &str) = ("sys.rs", "        72 => do_fcntl(", "        72 if (5..=7).contains(&a[1]) => locks(p, a),\n        72 => do_fcntl(");

/// The line a complaint asks for: its fingerprint stands last, between brackets.
fn print_of(p: &[String], key: &str) -> String {
    let l = p.iter().find(|l| l.contains(&format!("no line `{key}`"))).unwrap_or_else(|| panic!("{key}: {p:#?}"));
    l.rsplit('(').next().unwrap().trim_end_matches(')').to_string()
}

#[test]
fn an_arm_with_a_condition_wants_its_own_line() {
    let d = changed("guard", &[FCNTL]);
    let p = table(&d, &hand()).unwrap_err();
    // the condition is told, and nothing else is: the plain arm below is found as before
    assert_eq!(p.len(), 1, "{p:#?}");
    assert!(p[0].contains("call 72 (fcntl)") && p[0].contains("`if (5 ..= 7) . contains (& a [1])`"), "{p:#?}");
    let f = print_of(&p, "72-if");
    let getfd = hand().lines().find(|l| l.starts_with("72\t")).unwrap().split('\t').nth(4).unwrap().to_string();
    let h = format!("{}72-if\tnote\tsys.rs:1\tguard\t{f}\tread\tlocks\n72/5,72/6,72/7\tlinux\tsys.rs:1\tdo_fcntl\t{getfd}\t-\tlocks\n", hand());
    let t = table(&d, &h).unwrap_or_else(|p| panic!("{}", p.join("\n")));
    assert_eq!(t.guards["72-if"].1, "(5 ..= 7) . contains (& a [1])");
    assert_eq!((t.sub[&(72, 6)].kind.clone(), t.sub[&(72, 1)].kind.clone()), (Kind::Linux, Kind::Linux));
    assert!(una_lane::report::table_text(&t).contains("first, if (5 ..= 7) . contains (& a [1]): sys.rs:"));
    // another condition is another arm
    let d = changed("guard2", &[(FCNTL.0, FCNTL.1, "        72 if (6..=7).contains(&a[1]) => locks(p, a),\n        72 => do_fcntl(")]);
    let p = table(&d, &h).unwrap_err();
    assert!(p.len() == 1 && p[0].contains("this arm changed") && p[0].contains("`72-if`"), "{p:#?}");
    // a line for an arm that is not there
    let p = table(&crates().join(ABI), &h).unwrap_err();
    assert!(p.iter().any(|l| l.contains("`72-if`: no arm with a condition")), "{p:#?}");
}

#[test]
fn a_condition_does_not_stand_for_the_number() {
    // alone: what the call answers otherwise is not known; on every number: nothing below it is
    let d = changed("alone", &[("sys.rs", "        63 => {", "        137 if a[0] == 0 => 0,\n        63 => {"), ("sys2.rs", "        _ => return super::sys3::handle(", "        n if n > 400 => 0,\n        _ => return super::sys3::handle(")]);
    let p = table(&d, &hand()).unwrap_err();
    assert!(p.iter().any(|l| l.contains("call 137 (statfs) is served only `if a [0] == 0`")), "{p:#?}");
    assert!(p.iter().any(|l| l.contains("does not know: `n if n > 400")), "{p:#?}");
}

/// Both stood in the bench's copy at e565e58a3, and the reader told the first as an end of the process and the second not at all.
#[test]
fn what_stands_around_the_tables_is_named() {
    let d = changed("around", &[
        ("mod.rs", "    let rc = signal::deliver(", "    if nr == 24 {\n        crate::arch::sched::yield_now();\n    }\n    let rc = signal::deliver("),
        ("sys.rs", "nr: u64, a: [u64; 6]) -> i64 {\n    match nr {", "nr: u64, a: [u64; 6]) -> i64 {\n    if matches!(nr, 9 | 56) && low() {\n        return -12;\n    }\n    match nr {"),
    ]);
    let p = table(&d, &hand()).unwrap_err();
    assert_eq!(p.len(), 2, "{p:#?}");
    assert!(p.iter().any(|l| l.contains("fn dispatch does more for call 24 (sched_yield)") && l.contains("no line `24` of fn dispatch")), "{p:#?}");
    assert!(p.iter().any(|l| l.contains("before its table") && l.contains("matches ! (nr , 9 | 56) && low ()")), "{p:#?}");
    let g = print_of(&p, "sys-if");
    let h = format!("{}sys-if\tnote\tsys.rs:1\tguard\t{g}\tread\tno memory\n24\tlinux\tmod.rs:1\tdispatch\tDISPATCH\t-\tyields\n", hand());
    let p = table(&d, &h).unwrap_err();
    assert_eq!(p.len(), 1, "{p:#?}");
    let now = p[0].split(" -> ").nth(1).unwrap()[..16].to_string();
    let t = table(&d, &h.replace("DISPATCH", &now)).unwrap_or_else(|p| panic!("{}", p.join("\n")));
    assert_eq!((t.acts[&24].kind.clone(), t.acts[&60].kind.clone(), t.acts[&231].kind.clone()), (Kind::Linux, Kind::Linux, Kind::Linux));
    assert!(una_lane::report::table_text(&t).contains("before the table, if matches ! (nr , 9 | 56) && low (): sys.rs:"));
}

/// The bench's copy has a fourth table; a list of three files hid it.
#[test]
fn every_table_is_followed() {
    let d = changed("fourth", &[("sys3.rs", "        _ => return None,\n    })\n}", "        _ => return super::fpu::handle(p, nr, a),\n    })\n}\n")]);
    let f = d.join("fpu.rs");
    let b = std::fs::read_to_string(&f).unwrap();
    std::fs::write(&f, format!("{b}\npub fn handle(p: &P, nr: u64, a: [u64; 6]) -> Option<i64> {{\n    Some(match nr {{\n        137 => statfs(p, a[0], a[1]),\n        _ => return None,\n    }})\n}}\n")).unwrap();
    let p = table(&d, &hand()).unwrap_err();
    assert!(p.len() == 1 && p[0].contains("fpu.rs:") && p[0].contains("call 137 (statfs) is served here"), "{p:#?}");
}

#[test]
fn a_helper_of_ioctl_and_one_bound_for_all_strings_are_read() {
    let ioctl = ("sys.rs", "        16 => {", "        16 => {\n            if let Some(r) = super::sys3::fd_ioctl(p, a[0], a[1] as u32, a[2]) {\n                return r;\n            }");
    let help = ("sys3.rs", "/// `st_mode`", "pub fn fd_ioctl(p: &P, f: u64, req: u32, v: u64) -> Option<i64> {\n    Some(match req {\n        0x5421 => nb(p, f, v),\n        _ => return None,\n    })\n}\n/// `st_mode`");
    let args = ("proc.rs", "/// Children of", "const ARG_BYTES: usize = 384 << 10;\n/// Children of");
    let dev = ("fd.rs", "/// A fresh pipe:", "pub const NULL: &str = \"/dev/null\";\npub const TTY: &str = \"/dev/tty\";\n/// A fresh pipe:");
    let d = changed("bench", &[ioctl, help, args, dev]);
    let p = table(&d, &hand()).unwrap_err();
    assert!(p.iter().any(|l| l.contains("ioctl request 0x5421 is served and hand.tsv has no line `16/0x5421`")), "{p:#?}");
    let new = |k: &str| p.iter().find(|l| l.contains(&format!("hand.tsv `{k}` was written"))).unwrap().split(" -> ").nth(1).unwrap()[..16].to_string();
    let old = |k: &str| hand().lines().find(|l| l.starts_with(&format!("{k}\t"))).unwrap().split('\t').nth(4).unwrap().to_string();
    let (arm, pipe) = (new("16"), old("pipe"));
    let h = format!(
        "{}16/0x5421\tlinux\tsys.rs:1\tarm\t{arm}\t-\tFIONBIO\npath:/dev/null\tlinux\tfd.rs:1\tnew_pipe\t{pipe}\tread\tthere\npath:/dev/tty\tnote\tfd.rs:1\tnew_pipe\t{pipe}\tread\tknown, not there\n",
        hand().replace(&old("16"), &arm)
    );
    let h = h.replace("16/0x5421\tlinux\tsys.rs:1\tarm", "16/0x5421\tlinux\tsys.rs:1\tarm");
    let t = table(&d, &h).unwrap_or_else(|p| panic!("{}", p.join("\n")));
    assert_eq!(t.sub[&(16, 0x5421)].kind, Kind::Linux);
    assert_eq!((t.limits.exec_bytes, t.limits.exec_each, t.limits.exec_joint), (384 << 10, 1, true));
    assert_eq!(t.special, ["/dev/null", "/proc/self/exe"]);
}

/// The hand file for the bench's copy, whose source is on another branch: its form alone is judged here.
#[test]
fn the_benchs_hand_file_is_well_formed() {
    let b = std::fs::read_to_string(manifest().join("hand-bench.tsv")).unwrap();
    let mut seen = std::collections::BTreeSet::new();
    for l in b.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let c: Vec<&str> = l.split('\t').collect();
        assert_eq!(c.len(), 7, "{l}");
        assert!(matches!(c[1], "linux" | "absent" | "note") || una_lane::read::SHAPES.contains(&c[1]), "{l}");
        assert!(c[4].len() == 16 && c[4].bytes().all(|b| b.is_ascii_hexdigit()) && c[4] != "0".repeat(16), "{l}");
        assert!(c[2].rsplit_once(':').is_some_and(|(_, n)| n.parse::<u32>().is_ok_and(|n| n > 1)), "{l}");
        for k in c[0].split(',') {
            assert!(seen.insert(k.to_string()), "two lines for {k}");
        }
    }
    assert!(seen.len() > 150);
}

#[test]
fn names_are_in_order() {
    assert_eq!((names::name(0), names::name(332), names::name(435), names::name(999)), ("read", "statx", "clone3", "?"));
    assert!((0..=names::LAST).filter(|n| names::name(*n) != "?").count() > 370);
}
