// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFENTRY (LEDGER SR2195): each opcode of each map, under the prefixes that change a length, against llvm-objdump. Where it
// reads an instruction, ours is as long; where it says <unknown>, ours may say anything (the walk is in data there).
// `UNAOS_X86_ALL=1` takes every ModRM byte with every prefix set (some minutes); without it a tenth of that.
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use x86_core::{Map, read};

#[path = "../../../test_fetch.rs"]
mod test_fetch;

/// A slot: an instruction, then bytes that are each one (NOP), so that a walk is in step again at the next.
const SLOT: usize = 32;
const NOP: u8 = 0x90;

fn objdump() -> Option<PathBuf> {
    let say = |a: &[&str]| Command::new("rustc").args(a).output().ok().map(|o| String::from_utf8(o.stdout).unwrap());
    let host = say(&["-vV"])?.lines().find_map(|l| l.strip_prefix("host: ").map(String::from))?;
    Some(PathBuf::from(say(&["--print", "sysroot"])?.trim()).join("lib/rustlib").join(host).join("bin/llvm-objdump")).filter(|p| p.is_file())
}

/// An ELF whose `.text` is `code`, at address 0.
fn elf(code: &[u8]) -> Vec<u8> {
    let names = b"\0.text\0.names\0";
    let (text, at) = (64, 64 + code.len());
    let heads = (at + names.len()).next_multiple_of(8);
    let mut b = vec![0u8; 64];
    b[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    let put = |b: &mut [u8], at: usize, v: u64, n: usize| b[at..at + n].copy_from_slice(&v.to_le_bytes()[..n]);
    for (at, v, n) in [(16, 1, 2), (18, 62, 2), (20, 1, 4), (40, heads as u64, 8), (52, 64, 2), (58, 64, 2), (60, 3, 2), (62, 2, 2)] {
        put(&mut b, at, v, n);
    }
    b.extend_from_slice(code);
    b.extend_from_slice(names);
    b.resize(heads + 64 * 3, 0);
    for (i, name, kind, flags, off, len) in [(1, 1, 1, 6, text, code.len()), (2, 7, 3, 0, at, names.len())] {
        let h = heads + 64 * i;
        for (o, v, n) in [(0, name, 4), (4, kind, 4), (8, flags, 8), (24, off as u64, 8), (32, len as u64, 8), (48, 1, 8)] {
            put(&mut b, h + o, v, n);
        }
    }
    b
}

/// What stands before the opcode, by the thing it tries.
const PREFIXES: [(&str, &[u8]); 20] = [
    ("none", &[]),
    ("66, 16-bit operand", &[0x66]),
    ("67, 32-bit address", &[0x67]),
    ("REX.W, 64-bit operand", &[0x48]),
    ("REX.B", &[0x41]),
    ("66 before REX.W: W wins", &[0x66, 0x48]),
    ("REX not next to the opcode is dropped", &[0x48, 0x66]),
    ("F2", &[0xF2]),
    ("F3", &[0xF3]),
    ("F2 REX.W", &[0xF2, 0x48]),
    ("F3 REX.W", &[0xF3, 0x48]),
    ("66 F2", &[0x66, 0xF2]),
    ("66 F3", &[0x66, 0xF3]),
    ("LOCK", &[0xF0]),
    ("FS", &[0x64]),
    ("GS REX.W", &[0x65, 0x48]),
    ("CS", &[0x2E]),
    ("66 67", &[0x66, 0x67]),
    ("67 REX.W", &[0x67, 0x48]),
    ("67 GS REX.WB", &[0x67, 0x65, 0x49]),
];
const MAPS: [(&str, &[u8]); 4] = [("one", &[]), ("0F", &[0x0F]), ("0F 38", &[0x0F, 0x38]), ("0F 3A", &[0x0F, 0x3A])];
const VECTORS: [(&str, &[u8]); 21] = [
    ("VEX2 none", &[0xC5, 0xF8]),
    ("VEX2 66", &[0xC5, 0xFD]),
    ("VEX2 F3", &[0xC5, 0xFA]),
    ("VEX2 F2", &[0xC5, 0xFB]),
    ("VEX3 0F", &[0xC4, 0xE1, 0x79]),
    ("VEX3 0F W", &[0xC4, 0xC1, 0xF9]),
    ("VEX3 0F38 66", &[0xC4, 0xE2, 0x7D]),
    ("VEX3 0F38 66 W", &[0xC4, 0xE2, 0xF9]),
    ("VEX3 0F38 F2", &[0xC4, 0xE2, 0x7B]),
    ("VEX3 0F3A 66", &[0xC4, 0xE3, 0x7D]),
    ("VEX3 0F3A 66 W", &[0xC4, 0xE3, 0xFD]),
    ("EVEX 0F", &[0x62, 0xF1, 0x7C, 0x48]),
    ("EVEX 0F 66", &[0x62, 0xF1, 0x7D, 0x48]),
    ("EVEX 0F 66 W, masked", &[0x62, 0xF1, 0xFD, 0x49]),
    ("EVEX 0F38 66", &[0x62, 0xF2, 0x7D, 0x48]),
    ("EVEX 0F38 66 W", &[0x62, 0xF2, 0xFD, 0x48]),
    ("EVEX 0F3A 66", &[0x62, 0xF3, 0x7D, 0x48]),
    ("EVEX map 5", &[0x62, 0xF5, 0x7C, 0x48]),
    ("EVEX map 6 66", &[0x62, 0xF6, 0x7D, 0x48]),
    ("XOP 8", &[0x8F, 0xE8, 0x78]),
    ("XOP 9 and 10", &[0x8F, 0xE9, 0x78]),
];
/// Every way to say an operand: no displacement, a SIB with and without a base, from RIP, 8 bits, 32 bits, a register.
const OPERANDS: [&[u8]; 10] = [&[0x00], &[0x04, 0x20], &[0x04, 0x25], &[0x05], &[0x41], &[0x44, 0x24], &[0x83], &[0x84, 0x25], &[0xC0], &[0xC1]];

#[derive(Default)]
struct Tally {
    same: u64,
    unknown: u64,
    ours_too: u64,
    choice: u64,
    wrong: Vec<String>,
}

/// Where we differ on purpose. APX (a first opcode D5) is not read. A near jump with a 66 prefix has 32 bits, as Intel's manual
/// says and its processors do; LLVM reads 16, as AMD's do. No compiler writes one.
/// With 66 and a lock hint (F2, F3) LLVM reads an immediate of 32 bits; the hint does not undo the 66.
fn by_choice(s: &[u8], theirs: usize, ours: Option<usize>) -> bool {
    let op = s.iter().position(|b| !matches!(b, 0x26 | 0x2E | 0x36 | 0x3E | 0x40..=0x4F | 0x64..=0x67 | 0xF0 | 0xF2 | 0xF3)).unwrap();
    match s[op] {
        0xD5 => ours.is_none(),
        0xE9 => s[..op].contains(&0x66) && ours == Some(theirs + 2),
        0x0F if s[op + 1] & 0xF0 == 0x80 => s[..op].contains(&0x66) && ours == Some(theirs + 2),
        0xF7 | 0x69 | 0x81 | 0xC7 | 0x05 | 0x0D | 0x15 | 0x1D | 0x25 | 0x2D | 0x35 | 0x3D | 0x68 | 0xA9 | 0xB8..=0xBF => s[..op].contains(&0x66) && s[..op].iter().any(|b| matches!(b, 0xF2 | 0xF3)) && ours == Some(theirs - 2),
        _ => false,
    }
}

/// Every slot's first instruction, by both.
fn compare(tool: &PathBuf, what: &str, slots: &[[u8; SLOT]], t: &mut Tally) {
    let f = std::env::temp_dir().join(format!("x86-core-{}-{:?}", std::process::id(), std::thread::current().id()));
    std::fs::write(&f, elf(&slots.concat())).unwrap();
    let mut run = Command::new(tool).args(["-d", "--no-show-raw-insn"]).arg(&f).stdout(Stdio::piped()).spawn().unwrap();
    // For each slot: is its first instruction known, and where does the next one start?
    let mut first: Vec<Option<(bool, usize)>> = vec![None; slots.len()];
    let mut open: Option<(usize, bool)> = None;
    let mut lone = false;
    for l in BufReader::new(run.stdout.take().unwrap()).split(b'\n') {
        let l = String::from_utf8_lossy(&l.unwrap()).into_owned();
        let Some((at, rest)) = l.trim_start().split_once(':') else { continue };
        let Ok(at) = usize::from_str_radix(at, 16) else { continue };
        // A prefix that means nothing to its instruction has a line of its own: it still belongs to it.
        const PREFIX: [&str; 15] = ["lock", "rep", "repne", "data16", "addr32", "cs", "ds", "es", "ss", "fs", "gs", "xacquire", "xrelease", "notrack", "bnd"];
        let prefix = rest.split_whitespace().all(|w| PREFIX.contains(&w));
        if let Some((slot, known)) = open.take() {
            if at % SLOT != 0 && lone {
                open = Some((slot, known && !rest.contains("<unknown>")));
                lone = prefix;
                continue;
            }
            first[slot] = Some((known, at - slot * SLOT));
        }
        lone = prefix;
        if at % SLOT == 0 {
            open = Some((at / SLOT, !rest.contains("<unknown>")));
        }
    }
    assert!(run.wait().unwrap().success());
    std::fs::remove_file(&f).unwrap();
    for (i, s) in slots.iter().enumerate() {
        let (known, len) = first[i].unwrap_or_else(|| panic!("{what}: the walk was out of step at {:02x?}", &s[..12]));
        let ours = read(s).map(|n| n.len);
        match (known, ours == Some(len)) {
            (true, true) => t.same += 1,
            (true, false) if by_choice(s, len, ours) => t.choice += 1,
            (true, false) => t.wrong.push(format!("{what} {:02x?}: objdump {len}, ours {ours:?}", &s[..12])),
            (false, _) => {
                t.unknown += 1;
                t.ours_too += ours.is_some() as u64;
            }
        }
    }
}

#[test]
fn every_opcode_is_as_long_as_objdump_reads_it() {
    let Some(tool) = objdump() else { return test_fetch::skipped("no llvm-objdump in this toolchain (component llvm-tools)") };
    let all = std::env::var_os("UNAOS_X86_ALL").is_some();
    let mut heads: Vec<(String, Vec<u8>, bool)> = Vec::new();
    for (p, bytes) in PREFIXES {
        for (m, map) in MAPS {
            heads.push((format!("[{p}] {m}"), [bytes, map].concat(), p == "none"));
        }
    }
    heads.extend(VECTORS.iter().map(|(v, b)| (v.to_string(), b.to_vec(), false)));
    let mut t = Tally::default();
    for (what, head, plain) in &heads {
        let mut slots = Vec::new();
        for op in 0..=255u8 {
            let mut add = |tail: &[u8]| {
                let mut s = [NOP; SLOT];
                let n = head.len();
                s[..n].copy_from_slice(head);
                s[n] = op;
                s[n + 1..n + 1 + tail.len()].copy_from_slice(tail);
                slots.push(s);
            };
            if all || *plain && matches!(op, 0x01 | 0xAE | 0xC7) {
                (0..=255u8).for_each(|m| add(&[m, 0x25]));
            }
            for (i, o) in OPERANDS.iter().enumerate() {
                for reg in 0..8u8 {
                    if all || *plain || (i + op as usize) % 8 == reg as usize {
                        add(&[&[o[0] | reg << 3], &o[1..]].concat());
                    }
                }
            }
        }
        for some in slots.chunks(1 << 17) {
            compare(&tool, what, some, &mut t);
        }
    }
    println!("{} instructions as long as objdump's, {} it does not know ({} of them read here), {} other on purpose, {} other", t.same, t.unknown, t.ours_too, t.choice, t.wrong.len());
    assert!(t.wrong.is_empty(), "{}", t.wrong.iter().take(20000).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn the_fields_the_gate_asks_for() {
    // The load that killed a program on boot 20: movq -0x3b(%rip), %r13.
    let n = read(&[0x4C, 0x8B, 0x2D, 0xC5, 0xFF, 0xFF, 0xFF, 0x90]).unwrap();
    assert_eq!((n.len, n.map, n.opcode, n.wide, n.rip, n.segment), (7, Map::One, 0x8B, true, Some(-0x3B), false));
    assert_eq!(n.target(0x34, -0x3B), Some(0));
    assert_eq!((n.target(0x33, -0x3B), n.target(u64::MAX - 6, 1), n.target(u64::MAX, 1)), (None, None, None), "past an end is no address");
    let fs = read(&[0x64, 0x48, 0x8B, 0x05, 1, 0, 0, 0]).unwrap();
    assert!(fs.segment && fs.wide && fs.rip == Some(1));
    assert_eq!(read(&[0x67, 0x48, 0x8B, 0x05, 1, 0, 0, 0]).unwrap().rip, None, "67 cuts the address");
    assert_eq!(read(&[0xF3, 0x0F, 0x01, 0xE8]).unwrap().repeat, 0xF3);
    for (b, len, jump) in [(&[0xE8, 0xFB, 0xFF, 0xFF, 0xFF][..], 5, -5), (&[0xEB, 0xFE], 2, -2), (&[0x0F, 0x84, 1, 0, 0, 0], 6, 1), (&[0x74, 5], 2, 5), (&[0xE3, 5], 2, 5)] {
        let n = read(b).unwrap();
        assert_eq!((n.len, n.jump), (len, Some(jump)), "{b:02x?}");
    }
    // A move to or from a control or debug register names a register whatever the mode bits say (Intel SDM vol. 2, MOV CRn);
    // objdump does not read these with other mode bits, so it cannot judge them.
    for op in 0x20..=0x23 {
        assert_eq!(read(&[0x0F, op, 0x04, 0x25, 0, 0, 0, 0]).unwrap().len, 3);
    }
    // An immediate stands between the displacement and the end.
    let n = read(&[0x48, 0xC7, 0x05, 4, 0, 0, 0, 9, 9, 9, 9]).unwrap();
    assert_eq!((n.len, n.rip, n.target(100, 4)), (11, Some(4), Some(115)));
}

/// Random bytes and every cut: with overflow checks on, no panic, and nothing past the slice or the 15.
#[test]
fn no_bytes_panic() {
    assert!(cfg!(debug_assertions), "this pass is worth nothing without overflow checks");
    let mut x = 0x5EED_2195u64;
    let mut read_some = 0;
    for _ in 0..300_000 {
        let mut b = [0u8; 20];
        for c in b.chunks_mut(8) {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            c.copy_from_slice(&x.to_le_bytes()[..c.len()]);
        }
        let whole = read(&b);
        for cut in 0..=b.len() {
            match (read(&b[..cut]), whole) {
                (Some(n), Some(w)) => assert!(n == w && n.len <= cut && n.len <= 15 && n.len > 0),
                (Some(n), None) => panic!("{b:02x?} cut to {cut} is {n:?}, whole it is none"),
                (None, w) => assert!(w.is_none_or(|w| w.len > cut), "{b:02x?} cut to {cut} is none, and {w:?} fits"),
            }
        }
        read_some += whole.is_some() as u32;
    }
    assert!(read_some > 100_000, "{read_some}");
    // Fourteen prefixes leave room for one byte, fifteen for none.
    assert_eq!(read(&[&[0x66u8; 14][..], &[0x90, 0x90]].concat()).unwrap().len, 15);
    assert_eq!(read(&[&[0x66u8; 15][..], &[0x90]].concat()), None);
}
