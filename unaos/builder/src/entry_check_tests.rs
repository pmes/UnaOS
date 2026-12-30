// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFENTRY (LEDGER SR2195): the gate against scripts/elf-entry-check.sh and llvm-objdump, on small images and, where the
// environment names them, on staged programs (UNAOS_STAGED_ELFS, split by `:`) and a kernel (UNAOS_KERNEL_ELF). Nothing is run.
use super::*;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};

const XWIN: u64 = USER_XWIN_VA_X86;

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/elf-entry-check.sh")
}
fn tool() -> Option<PathBuf> {
    crate::elf_out::tests::tools().map(|t| t.join("llvm-objdump")).filter(|t| t.is_file())
}
fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("entry-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A program with `.text` at `base`, and `.rodata` with these words one page on; its entry is `entry` bytes into `.text`.
pub(crate) fn image(base: u64, text: &[u8], words: &[u64], entry: u64) -> Vec<u8> {
    let data: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let names = b"\0.text\0.rodata\0.names\0";
    let (t, d) = (0x1000, 0x1000 + text.len().next_multiple_of(4096));
    let n = d + data.len();
    let heads = (n + names.len()).next_multiple_of(8);
    let mut b = vec![0u8; heads + 64 * 4];
    let put = |b: &mut [u8], at: usize, v: u64, n: usize| b[at..at + n].copy_from_slice(&v.to_le_bytes()[..n]);
    b[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    for (at, v, n) in [(16, 2, 2), (18, 62, 2), (20, 1, 4), (24, base.wrapping_add(entry), 8), (32, 64, 8), (40, heads as u64, 8), (52, 64, 2), (54, 56, 2), (56, 2, 2), (58, 64, 2), (60, 4, 2), (62, 3, 2)] {
        put(&mut b, at, v, n);
    }
    let after = base + (d - t) as u64;
    for (i, flags, off, va, len) in [(0, 5, t, base, text.len()), (1, 4, d, after, data.len())] {
        for (o, v, n) in [(0, 1, 4), (4, flags, 4), (8, off as u64, 8), (16, va, 8), (24, va, 8), (32, len as u64, 8), (40, len as u64, 8), (48, 4096, 8)] {
            put(&mut b, 64 + 56 * i + o, v, n);
        }
    }
    b[t..t + text.len()].copy_from_slice(text);
    b[d..n].copy_from_slice(&data);
    b[n..n + names.len()].copy_from_slice(names);
    for (i, name, kind, flags, va, off, len) in [(1, 1, 1, 6, base, t, text.len()), (2, 7, 1, 2, after, d, data.len()), (3, 15, 3, 0, 0, n, names.len())] {
        for (o, v, n) in [(0, name, 4), (4, kind, 4), (8, flags, 8), (16, va, 8), (24, off as u64, 8), (32, len as u64, 8), (48, 1, 8)] {
            put(&mut b, heads + 64 * i + o, v, n);
        }
    }
    b
}

const PREFIX: [&str; 16] = ["lock", "rep", "repne", "data16", "addr32", "rex64", "cs", "ds", "es", "ss", "fs", "gs", "xacquire", "xrelease", "notrack", "bnd"];

/// The rules and places of the refusals, and the last line, without what a refusal shows of the instruction.
fn gist(said: &str) -> Vec<String> {
    said.lines().map(|l| l.split(" — ").next().unwrap().to_string()).collect()
}

/// The script's word on a file. `None` without what it needs.
fn theirs(f: &Path) -> Option<(String, bool)> {
    tool()?;
    let o = Command::new("bash").arg(script()).arg(f).output().ok()?;
    let said = String::from_utf8_lossy(&o.stdout).into_owned();
    (!said.is_empty()).then_some((said, o.status.success()))
}

const NEEDS: &str = "elf-entry-check.sh needs bash, python3 and llvm-objdump (component llvm-tools)";

/// `load` X(%rip) into `reg`, 7 bytes, X from its end.
fn rip(load: bool, by: i32) -> Vec<u8> {
    [&[0x4C, if load { 0x8B } else { 0x8D }, 0x2D][..], &by.to_le_bytes()].concat()
}
fn code(parts: &[&[u8]]) -> Vec<u8> {
    let mut c = parts.concat();
    c.resize(c.len().max(200), 0x90);
    c
}

#[test]
fn each_rule_is_the_scripts() {
    let d = dir("rules");
    let f = d.join("X.ELF");
    let nops = [0x90u8; 70];
    let far = code(&[&nops]);
    let same = |what: &str, img: &[u8], bad: &[&str]| {
        let (said, ok) = check("X.ELF", img);
        assert_eq!(ok, bad.is_empty(), "{what}: {said}");
        for b in bad {
            assert!(said.contains(b), "{what}: {said}");
        }
        assert_eq!(said.matches("refused").count(), bad.len(), "{what}: {said}");
        std::fs::write(&f, img).unwrap();
        match theirs(&f) {
            Some((t, their_ok)) => {
                assert_eq!((gist(&said), ok), (gist(&t), their_ok), "{what}");
                true
            }
            None => false,
        }
    };
    let with = |base: u64, tail: &[u8]| image(base, &code(&[&nops, tail]), &[1, 2], 0);
    let to = |target: i64| i32::try_from(target - 77).unwrap();
    let size = 200i64;
    let bash = same("nothing wrong", &image(XWIN, &far, &[1], 0), &[]);
    // Boot 20: the slot of a discarded .got became address 0, the program's own first bytes.
    same("what flew", &with(XWIN, &rip(true, to(0))), &["refused got-at-0 at entry+0x46"]);
    same("the 64th byte", &with(XWIN, &rip(true, to(63))), &["refused got-at-0"]);
    same("the 65th byte", &with(XWIN, &rip(true, to(64))), &[]);
    same("an address of the start", &with(XWIN, &rip(false, to(0))), &[]);
    same("a load before the image", &with(XWIN, &rip(true, to(-1))), &["refused dangling at entry+0x46"]);
    same("an address before the image", &with(XWIN, &rip(false, to(-1))), &["refused dangling"]);
    same("one past the end", &with(XWIN, &rip(false, to(size))), &[]);
    same("two past the end", &with(XWIN, &rip(false, to(size + 1))), &["refused dangling"]);
    same("below address 0", &with(0, &rip(false, to(-1))), &["refused dangling"]);
    // The fixed model may reach its window's landmarks.
    same("fixed: the last landmark", &with(0, &rip(false, to(0x14_8FFF))), &[]);
    same("fixed: past the landmarks", &with(0, &rip(true, to(0x14_9000))), &["refused dangling"]);
    same("elf: no landmarks", &with(XWIN, &rip(false, to(0x14_8FFF))), &["refused dangling"]);
    // Near the entry, where that is not the start; and a refusal before the entry.
    let late = code(&[&rip(true, 140 - 7), &nops]);
    same("a load from the entry's bytes", &image(XWIN, &late, &[1], 100), &["refused got-at-0 at entry-0x64"]);
    same("a load from the image's start, the entry elsewhere", &image(XWIN, &code(&[&rip(true, -7), &nops]), &[1], 100), &["refused got-at-0 at entry-0x64"]);
    // Not of the shape: another size, a segment, a 32-bit address, a store, an immediate behind it.
    for other in [&[0x44u8, 0x8B, 0x2D][..], &[0x64, 0x4C, 0x8B, 0x2D], &[0x4C, 0x89, 0x2D], &[0x48, 0xC7, 0x05], &[0x48, 0x63, 0x05]] {
        same("another shape", &with(XWIN, &[other, &(-200i32).to_le_bytes(), &[0; 4]].concat()), &[]);
    }
    // The third rule ends 64 bytes on.
    let at = |n: usize| image(XWIN, &code(&[&nops[..n], &[0xF4]]), &[1], 0);
    same("hlt at the 64th byte", &at(63), &["refused entry-insn at entry+0x3f"]);
    same("hlt at the 65th byte", &at(64), &[]);
    same("hlt at the first", &at(0), &["refused entry-insn at entry+0x0"]);
    same("two rules at once", &image(XWIN, &code(&[&rip(true, -7), &[0xCC]]), &[1], 0), &["refused got-at-0 at entry+0x0", "refused entry-insn at entry+0x7"]);
    std::fs::remove_dir_all(&d).unwrap();
    if !bash {
        crate::test_fetch::skipped(NEEDS);
    }
}

#[test]
fn stricter_than_the_script_in_two_places() {
    let no = |img: &[u8], why: &str| {
        let (said, ok) = check("X.ELF", img);
        assert!(!ok && said.contains(why) && said.ends_with(" -> FAIL ::\n"), "{said}");
    };
    no(&image(XWIN, &code(&[&[0x90, 0x06, 0x90]]), &[1], 0), "refused entry-insn at entry+0x1 — 06 ::");
    no(&image(XWIN, &[0x90, 0x48], &[1], 0), "refused entry-insn at entry+0x1 — 48 ::");
    no(&image(XWIN, &code(&[]), &[1], 200), "its entry is in no code section");
    no(&image(XWIN, &code(&[]), &[1], u64::MAX), "its entry is in no code section");
    let mut none = image(XWIN, &code(&[]), &[1], 0);
    let heads = u64::from_le_bytes(none[40..48].try_into().unwrap()) as usize;
    none[heads + 64 + 8] = 2; // .text without its execute flag
    no(&none, "has no code section");
    let mut other = image(XWIN, &code(&[]), &[1], 0);
    other[18] = 183;
    no(&other, "is not an x86_64 ELF");
    no(b"", "is not an x86_64 ELF");
    // With the rest in order the short last instruction is no fault outside the entry's bytes.
    assert!(check("X.ELF", &image(XWIN, &[&[0x90; 100][..], &[0x48]].concat(), &[1], 0)).1);
}

/// Data that swallows the instruction behind it. A linear walk, the script's too, never sees that load.
#[test]
fn a_load_behind_data_is_seen_where_anything_points_at_it() {
    let nops = [0x90u8; 70];
    // `movabs $imm64, %rax` is two bytes of data and eight of what follows: the whole load and one more.
    let hidden = |before: &[u8], words: &[u64], tail: &[u8]| {
        let mut t = [&nops[..], before, &[0x48, 0xB8]].concat();
        let at = t.len();
        t.extend(rip(true, -1000));
        t.extend_from_slice(tail);
        (check("X.ELF", &image(XWIN, &code(&[&t]), words, 0)), at as u64)
    };
    let seen = |((said, ok), at): ((String, bool), u64), what: &str| {
        assert!(!ok && said.contains(&format!("refused dangling at entry+{at:#x} — 4c 8b 2d")), "{what}: {said}");
        assert!(!said.contains("perhaps"), "{what}: {said}");
    };
    seen(hidden(&[0xEB, 2], &[1], &[]), "a short jump over the data");
    seen(hidden(&[0xE8, 2, 0, 0, 0], &[1], &[]), "a call");
    seen(hidden(&[0x0F, 0x85, 2, 0, 0, 0], &[1], &[]), "a conditional jump");
    seen(hidden(&rip(false, 2), &[1], &[]), "an address load");
    seen(hidden(&[], &[7, XWIN + 72], &[]), "a pointer in the data");
    // From behind: the jump comes after the data. And through a second place that only the first one names.
    let back = -(7 + 1 + 2i8);
    seen(hidden(&[], &[1], &[0x90, 0xEB, back as u8]), "a jump back");
    let mut t = [&nops[..], &[0xEB, 2, 0x48, 0xB8], &[0xEB, 12], &[0x90; 6]].concat();
    t.extend([0x90, 0x90, 0x90, 0x90, 0x48, 0xB8]);
    let at = t.len();
    t.extend(rip(true, -1000));
    seen((check("X.ELF", &image(XWIN, &code(&[&t]), &[1], 0)), at as u64), "a jump that only the second walk reads");
    // Nothing points there: it is named, and refuses nothing, for in good code such bytes happen.
    let ((said, ok), at) = hidden(&[], &[1], &[]);
    assert!(ok && said.contains(&format!("perhaps dangling at {:#x}, inside another instruction, and nothing points there: not refused", XWIN + at)), "{said}");
    // The script's walk, and what it makes of the first.
    let d = dir("hidden");
    let t = [&nops[..], &[0xEB, 2, 0x48, 0xB8], &rip(true, -1000)].concat();
    std::fs::write(d.join("X.ELF"), image(XWIN, &code(&[&t]), &[1], 0)).unwrap();
    match theirs(&d.join("X.ELF")) {
        Some((said, ok)) => {
            assert!(ok, "the script sees it by now: {said}");
            // The count is the linear walk's, however often a place is walked from.
            let count = |s: &str| s.split_whitespace().find(|w| w.starts_with("insns=")).unwrap().to_string();
            assert_eq!(count(&check("X.ELF", &std::fs::read(d.join("X.ELF")).unwrap()).0), count(&said));
        }
        None => crate::test_fetch::skipped(NEEDS),
    }
    std::fs::remove_dir_all(&d).unwrap();
}

/// The third rule's list is the script's own pattern, read out of the script, asked of every opcode of the first two maps with
/// every ModRM byte and with the prefixes that change a name.
#[test]
fn what_ring_3_cannot_do_is_the_scripts_list() {
    const SLOT: usize = 32;
    let Some(tool) = tool() else { return crate::test_fetch::skipped(NEEDS) };
    let mut slots: Vec<[u8; SLOT]> = Vec::new();
    for head in [&[][..], &[0x66], &[0x48], &[0xF3], &[0xF2]] {
        for map in [&[][..], &[0x0F]] {
            for op in 0..=255u8 {
                for m in 0..=255u8 {
                    let mut s = [0x90u8; SLOT];
                    let b = [head, map, &[op, m]].concat();
                    s[..b.len()].copy_from_slice(&b);
                    slots.push(s);
                }
            }
        }
    }
    let d = dir("list");
    let f = d.join("all");
    std::fs::write(&f, image(0, &slots.concat(), &[], 0)).unwrap();
    // The script's two names and its condition, as they stand there; its own listing.
    let py = r#"
import re, subprocess, sys
src = open(sys.argv[1]).read()
seg = re.search(r"^SEG = .*$", src, re.M).group(0)
bad = re.search(r"^BAD = re\.compile\(.*?\)\$'\)$", src, re.M | re.S).group(0)
line = re.search(r"^LINE = .*$", src, re.M).group(0)
cond = re.search(r"        if (BAD\.match\(mn\).*?):\n", src, re.S).group(1)
exec(seg); exec(bad); exec(line)
test = compile(cond.replace("\\\n", " "), "cond", "eval")
p = subprocess.Popen([sys.argv[2], "-d", "--no-show-raw-insn", sys.argv[3]], stdout=subprocess.PIPE, text=True)
for ln in p.stdout:
    m = LINE.match(ln)
    if not m or int(m.group(1), 16) % 32: continue
    mn, ops = m.group(2), m.group(3)
    o = ops.split('#')[0].strip()
    dst = o.split(',')[-1].strip() if o else ''
    print(m.group(1), '?' if mn == '<unknown>' else 'x' if eval(test) else '-', mn, ops)
"#;
    let o = match Command::new("python3").args(["-I", "-c", py]).arg(script()).arg(&tool).arg(&f).output() {
        Ok(o) => o,
        Err(_) => return crate::test_fetch::skipped(NEEDS),
    };
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let (mut n, mut both, mut hidden) = (0, 0, 0);
    let mut wrong = Vec::new();
    for l in String::from_utf8(o.stdout).unwrap().lines() {
        let mut w = l.splitn(4, ' ');
        let at = usize::from_str_radix(w.next().unwrap(), 16).unwrap() / SLOT;
        let (theirs, name) = (w.next().unwrap(), w.next().unwrap());
        let ours = read(&slots[at]).is_some_and(|i| not_for_ring3(&i));
        n += 1;
        match theirs {
            "?" => {}
            "x" if ours => both += 1,
            "-" if !ours => {}
            // A prefix with a name of its own stands in front of the name the script asks for.
            "-" if ours && PREFIX.contains(&name) => hidden += 1,
            _ => wrong.push(format!("{:02x?} {l}: ours {ours}", &slots[at][..5])),
        }
    }
    println!("{n} forms: {both} refused by both, {hidden} by us alone behind a prefix's name, {} other", wrong.len());
    assert!(n == slots.len() && both > 1000);
    assert!(wrong.is_empty(), "{}", wrong.iter().take(60).cloned().collect::<Vec<_>>().join("\n"));
    std::fs::remove_dir_all(&d).unwrap();
}

/// Where objdump's walk and ours part, and whether that is in what it calls <unknown>.
fn boundaries(tool: &Path, f: &Path) -> (usize, Vec<(u64, u64)>, Vec<(u64, u64)>) {
    let b = std::fs::read(f).unwrap();
    let im = Image::read(&b).unwrap();
    let mut run = Command::new(tool).args(["-d", "-z", "--no-show-raw-insn"]).arg(f).stdout(Stdio::piped()).spawn().unwrap();
    // Address, and whether it is an instruction.
    let mut at: Vec<(u64, bool)> = Vec::new();
    let mut lone = false;
    for l in BufReader::new(run.stdout.take().unwrap()).split(b'\n') {
        let l = String::from_utf8_lossy(&l.unwrap()).into_owned();
        let Some((a, rest)) = l.trim_start().split_once(":\t").or(l.trim_start().split_once(": ")) else { continue };
        let Ok(a) = u64::from_str_radix(a, 16) else { continue };
        if !lone {
            at.push((a, !rest.contains("<unknown>")));
        }
        lone = rest.split_whitespace().all(|w| PREFIX.contains(&w));
    }
    assert!(run.wait().unwrap().success());
    let theirs: std::collections::HashMap<u64, bool> = at.iter().copied().collect();
    let (mut n, mut data, mut bad) = (0, Vec::new(), Vec::new());
    for s in im.sections().filter(|s| s.flags & sections::SHF_EXECINSTR != 0) {
        let end = s.addr + s.data.len() as u64;
        let mut ours = std::collections::BTreeSet::new();
        let mut a = 0;
        while a < s.data.len() {
            ours.insert(s.addr + a as u64);
            a += read(&s.data[a..]).map_or(1, |n| n.len);
        }
        n += ours.len();
        // Every address that one of the two has and the other has not, gathered into stretches from one common place to the next.
        let mut all: Vec<u64> = ours.iter().copied().chain(at.iter().map(|x| x.0).filter(|x| (s.addr..end).contains(x))).collect();
        all.sort();
        all.dedup();
        let mut from = s.addr;
        let mut apart = false;
        let mut unknown = false;
        for x in all.into_iter().chain([end]) {
            let common = x == end || ours.contains(&x) && theirs.contains_key(&x);
            if !common {
                apart = true;
                unknown |= theirs.get(&x) == Some(&false);
                continue;
            }
            if apart {
                if unknown { data.push((from, x)) } else { bad.push((from, x)) }
            }
            (from, apart, unknown) = (x, false, theirs.get(&x) == Some(&false));
        }
    }
    (n, data, bad)
}

#[test]
fn built_programs_and_a_kernel_are_walked_as_objdump_walks_them() {
    let files = std::env::var("UNAOS_STAGED_ELFS").unwrap_or_default();
    let kernel = std::env::var("UNAOS_KERNEL_ELF").unwrap_or_default();
    let (mut total, mut stretches) = (0, 0);
    let Some(tool) = tool() else { return crate::test_fetch::skipped(NEEDS) };
    for f in files.split(':').chain([kernel.as_str()]).filter(|f| !f.is_empty()) {
        let (n, data, bad) = boundaries(&tool, Path::new(f));
        println!("{f}: {n} places, {} stretches of data where the walks part: {:x?}", data.len(), data);
        let b = std::fs::read(f).unwrap();
        let table = Image::read(&b).unwrap().symbols().unwrap();
        let known: Vec<&str> = include_str!("../recorded/kernel-data-in-text.txt").lines().filter(|l| !l.starts_with('#')).collect();
        let all: Vec<_> = table.iter().flat_map(|t| t.iter().flatten()).filter(|s| s.section != 0 && !s.name.is_empty()).collect();
        for (from, to) in &bad {
            let at = all.iter().map(|s| s.value).filter(|v| v <= from).max();
            let names: Vec<_> = all.iter().filter(|s| Some(s.value) == at).map(|s| String::from_utf8_lossy(s.name)).collect();
            assert!(names.iter().any(|n| known.contains(&&**n)), "{f}: they part in code, {from:#x} to {to:#x}: {names:?}");
        }
        println!("{} stretches in named data", bad.len());
        (total, stretches) = (total + n, stretches + data.len());
        if f == kernel {
            continue;
        }
        assert!(bad.is_empty());
        let (said, ok) = check(&Path::new(f).file_name().unwrap().to_string_lossy(), &std::fs::read(f).unwrap());
        assert!(ok && said.lines().count() == 1, "{said}");
        let Some((t, their_ok)) = theirs(Path::new(f)) else { return crate::test_fetch::skipped(NEEDS) };
        // The count of lines may differ in data, and with a prefix's own line; the rest is the script's.
        let rest = |s: &str| s.split_whitespace().filter(|w| !w.starts_with("insns=")).collect::<Vec<_>>().join(" ");
        assert_eq!((rest(&said), ok), (rest(&t), their_ok));
        println!("{}", said.trim_end());
    }
    println!("{total} places in all, {stretches} stretches");
    if files.is_empty() || kernel.is_empty() {
        crate::test_fetch::skipped("UNAOS_STAGED_ELFS or UNAOS_KERNEL_ELF names no built file");
    }
}

/// With overflow checks: every byte of a small image changed, and every cut.
#[test]
fn no_image_panics() {
    assert!(cfg!(debug_assertions));
    let good = image(XWIN, &code(&[&rip(false, 40), &[0xEB, 2, 0x48, 0xB8], &rip(true, 100)]), &[XWIN + 13, 5], 0);
    assert!(check("X", &good).1);
    let text = 0x1000..0x1000 + 40;
    for i in (0..0x1000 - 1).filter(|i| *i < 64 + 112).chain(text).chain(good.len() - 256..good.len()) {
        for v in [0u8, 1, 0x7F, 0x80, 0xFF, 0x48, 0xE9] {
            let mut b = good.clone();
            b[i] = v;
            check("X", &b);
        }
    }
    (0..good.len()).step_by(7).for_each(|n| drop(check("X", &good[..n])));
}
