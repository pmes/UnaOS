// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFELFS (LEDGER SR2187): the cargo lines are arroyo's, and every check refuses.
use super::*;

const RECORDED: &str = include_str!("../recorded/user-elfs.tsv");

/// Cargo's builds as arroyo's functions started them (builder/recorded/record.sh), and their order.
#[test]
fn cargo_is_started_as_arroyo_started_it() {
    let want: Vec<&str> = RECORDED.lines().filter(|l| l.split('\t').nth(2) == Some("cargo") && l.split('\t').nth(3) == Some("build")).collect();
    let w = Path::new("$W");
    let mut ours = vec![hello_line(w).show()];
    ours.extend(PROGRAMS.iter().map(|p| p.line(w).show()));
    assert_eq!(ours, want);
    assert_eq!(want.len(), 18);
    // The other starts of cargo are the stamps, of just the programs that have resources.
    let unaos = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let stamped: Vec<String> = RECORDED.lines().filter(|l| l.contains("\tuna-res\t")).map(|l| l.rsplit('/').next().unwrap().to_string()).collect();
    let res: Vec<String> = PROGRAMS.iter().filter(|p| unaos.join("crates").join(p.krate).join("res").is_dir()).map(|p| format!("{}-X86.ELF", p.name)).collect();
    assert_eq!(stamped, res);
    assert_eq!(RECORDED.lines().filter(|l| l.split('\t').nth(2) == Some("cargo")).count(), want.len() + stamped.len());
    // Where cargo leaves a program is where the script took it from.
    for (p, l) in PROGRAMS.iter().zip(RECORDED.lines().filter(|l| l.contains("--strip-all"))) {
        let f: Vec<&str> = l.split('\t').collect();
        let at = Path::new("/w");
        assert_eq!((f[4].replace("$W", "/w"), f[5].replace("$W", "/w")), (p.linked(at, None).display().to_string(), format!("/w/target/{}-X86.ELF", p.name)));
    }
    assert_eq!(PROGRAMS[0].linked(Path::new("/w"), Some(OsStr::new("/t"))), Path::new("/t/x86_64-unknown-none/release/user-stat"));
}

/// An x86 image with these loaded segments (address, bytes in memory) and this stack.
fn image(loads: &[(u64, u64)], stack: Option<u64>) -> Vec<u8> {
    let n = loads.len() + stack.is_some() as usize;
    let mut b = vec![0u8; 64 + 56 * n];
    b[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    let put = |b: &mut Vec<u8>, at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
    let ends = b"\0.shstrtab\0";
    let names = b.len() as u64;
    b.extend_from_slice(ends);
    let sh = b.len().next_multiple_of(8);
    b.resize(sh + 128, 0);
    for (at, v) in [(16, 2u16), (18, 62), (52, 64), (54, 56), (56, n as u16), (58, 64), (60, 2), (62, 1)] {
        put(&mut b, at, &v.to_le_bytes());
    }
    put(&mut b, 32, &64u64.to_le_bytes());
    put(&mut b, 40, &(sh as u64).to_le_bytes());
    let all = loads.iter().map(|&(v, m)| (PT_LOAD, v, m)).chain(stack.map(|m| (PT_GNU_STACK, 0, m)));
    for (i, (k, v, m)) in all.enumerate() {
        put(&mut b, 64 + 56 * i, &k.to_le_bytes());
        put(&mut b, 64 + 56 * i + 16, &v.to_le_bytes());
        put(&mut b, 64 + 56 * i + 40, &m.to_le_bytes());
    }
    for (at, v) in [(0, 1u32), (4, 3)] {
        put(&mut b, sh + 64 + at, &v.to_le_bytes());
    }
    for (at, v) in [(24, names), (32, ends.len() as u64), (48, 1)] {
        put(&mut b, sh + 64 + at, &v.to_le_bytes());
    }
    b
}

const X: u64 = USER_XWIN_VA_X86;
const MIB: u64 = 1 << 20;

#[test]
fn an_image_fits_its_window_to_the_byte() {
    for (loads, stack, want) in [
        (vec![(0, 16384)], None, Ok("model=fixed span=16384 cap=16384")),
        (vec![(0, 16385)], None, Err("does not fit its ring-3 window: model=fixed span=16385 cap=16384")),
        (vec![(4096, 100), (0x3000, 0x2000)], Some(MIB * 9), Ok("model=fixed span=16384 cap=16384")),
        (vec![(X, 100)], None, Ok("model=elf span=100 stack=65536 need=69732 cap=67108864")),
        (vec![(X + 4096, 100)], Some(0), Ok("model=elf span=100 stack=65536 need=73828 cap=67108864")),
        (vec![(X, 100)], Some(4097), Ok("model=elf span=100 stack=8192 need=12388 cap=67108864")),
        (vec![(X, 64 * MIB - 4096 - 65536)], None, Ok("model=elf span=67039232 stack=65536 need=67108864 cap=67108864")),
        (vec![(X, 64 * MIB - 4096 - 65535)], None, Err("does not fit its ring-3 window: model=elf span=67039233 stack=65536 need=67108865 cap=67108864")),
        (vec![(X, 100)], Some(MIB), Ok("model=elf span=100 stack=1048576 need=1052772 cap=67108864")),
        (vec![(X, 100)], Some(MIB + 1), Err("does not fit its ring-3 window: model=elf span=100 stack=1052672 need=1056868 cap=67108864")),
        (vec![], Some(4096), Err("no loaded segment")),
        (vec![(X, u64::MAX - X)], Some(u64::MAX), Err("a stack past the end of numbers")),
    ] {
        assert_eq!(window(&image(&loads, stack)), want.map(String::from).map_err(String::from), "{loads:x?} {stack:?}");
    }
    let mut arm = image(&[(0, 1)], None);
    arm[18] = 183;
    assert_eq!(window(&arm), Err("built for machine 183, not x86-64 (62)".into()));
    let mut big = image(&[(X, 100)], None);
    big.resize(USER_WINDOW_BYTES as usize, 0);
    assert!(window(&big).is_ok());
    big.push(0);
    assert_eq!(window(&big), Err("67108865 bytes > USER_WINDOW_BYTES (67108864)".into()));
}

/// The Python that stood in arroyo's user_elf_window_check, asked the same questions.
#[test]
fn the_window_check_says_what_the_script_said() {
    let script = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../arroyo")).unwrap_or_default();
    let Some(py) = script.split_once("\nuser_elf_window_check() {").and_then(|(_, t)| t.split_once("<<'PY'\n")?.1.split_once("\nPY\n")).map(|t| t.0) else {
        return crate::test_fetch::skipped("arroyo has no user_elf_window_check any more");
    };
    let dir = std::env::temp_dir().join(format!("user-elfs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("image");
    for stack in [None, Some(0), Some(1), Some(4096), Some(256 << 10), Some(MIB), Some(MIB + 1)] {
        for loads in [vec![(0, 16384)], vec![(0, 16385)], vec![(X, 5)], vec![(X + 8192, 5), (X, 1)], vec![(X - 1, 5)], vec![(X, 64 * MIB - 4096)], vec![(X, 64 * MIB - 4096 - 65536)], vec![(X, 63 * MIB - 4096)]] {
            let b = image(&loads, stack);
            std::fs::write(&f, &b).unwrap();
            let Ok(o) = Command::new("python3").args(["-I", "-c", py]).arg(&f).args([USER_WINDOW_BYTES.to_string(), X.to_string()]).output() else {
                return crate::test_fetch::skipped("no python3 to run arroyo's window check");
            };
            let theirs = String::from_utf8(o.stdout).unwrap().trim().to_string();
            assert!(!theirs.is_empty(), "{}", String::from_utf8_lossy(&o.stderr));
            let ours = window(&b);
            assert_eq!(ours.is_ok(), o.status.success(), "{loads:x?} {stack:?}: {theirs}");
            assert_eq!(ours.unwrap_or_else(|e| e).trim_start_matches("does not fit its ring-3 window: "), theirs);
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_program_is_stamped_after_the_strip_and_a_wrong_one_is_refused() {
    let unaos = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let linked = crate::entry_check::tests::image(X, &[0x90; 100], &[1], 0);
    let (plain, said) = finish("X", &linked, None, None).unwrap();
    let runs = ":: ELFENTRY: X entry=0x10000200000 insns=100 rip_refs=0 -> PASS ::";
    assert_eq!((plain.clone(), said), (elf_out::strip(&linked).unwrap(), format!("{} B file, {}\n{runs}", plain.len(), window(&linked).unwrap())));
    let halts = crate::entry_check::tests::image(X, &[0xF4; 100], &[1], 0);
    let e = finish("X", &halts, None, None).unwrap_err();
    assert!(e.contains("cannot run at its entry") && e.contains("refused entry-insn at entry+0x0"), "{e}");
    let res = unaos.join("crates/user-midden/res");
    let (stamped, _) = finish("X", &linked, Some(&res), Some("abc")).unwrap();
    assert_eq!(stamped, una_res::stamp(&plain, &una_res::build_block(&res, Some("abc")).unwrap()).unwrap());
    assert!(finish("X", &image(&[(0, 16385)], None), Some(&res), None).unwrap_err().contains("does not fit"));
    assert!(finish("X", b"\x7fELF", None, None).is_err());
    assert!(hello(&elf_out::strip(&image(&[(X, 100)], None)).unwrap()).unwrap_err().contains("no section .text"));
    let other = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    if other.starts_with(b"\x7fELF\x02\x01") {
        assert!(hello(&other).unwrap_err().starts_with("does not start with _start"), "another program's .text");
    }
}

/// The media's names, a name that is none, and a build that fails: nothing older is left in target/.
#[test]
fn a_failed_build_leaves_no_older_program() {
    assert!(chosen(&["VUG".into(), "NOPE".into()]).err().unwrap().starts_with("no program NOPE; there are HELLO STAT VUG"));
    let (h, p) = chosen(&["VUGC".into(), "HELLO".into()]).unwrap();
    assert_eq!((h, p.iter().map(|p| p.name).collect::<Vec<_>>()), (true, vec!["VUGC"]));
    let (h, p) = chosen(&[]).unwrap();
    assert_eq!((h, p.len()), (true, 17));
    let dir = std::env::temp_dir().join(format!("user-elfs-fail-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("target/APPS")).unwrap();
    for f in ["STAT-X86.ELF", "APPS/STAT.syms", "hello.bin"] {
        std::fs::write(dir.join("target").join(f), b"older").unwrap();
    }
    // No crates/user-stat here: cargo cannot even start in it.
    let e = all(&dir, &["STAT".into()], false).unwrap_err();
    assert!(e.starts_with("STAT: cargo did not start"), "{e}");
    let e = all(&dir, &["HELLO".into()], false).unwrap_err();
    assert!(e.starts_with("HELLO: cargo did not start"), "{e}");
    std::fs::create_dir_all(dir.join("crates/user-stat")).unwrap();
    let e = all(&dir, &["STAT".into()], false).unwrap_err();
    assert!(e.starts_with("STAT: cargo ended with"), "{e}");
    assert_eq!(std::fs::read_dir(dir.join("target")).unwrap().count(), 1, "only the empty APPS is left");
    assert_eq!(std::fs::read_dir(dir.join("target/APPS")).unwrap().count(), 0);
    std::fs::remove_dir_all(&dir).unwrap();
}
