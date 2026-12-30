// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFELFOUT (LEDGER SR2187): the three products against the LLVM tools that made them until now.
use super::*;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(program: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let o = Command::new(program).args(args).output().ok()?;
    assert!(o.status.success(), "{} {args:?}: {}", program.display(), String::from_utf8_lossy(&o.stderr));
    Some(o.stdout)
}

/// The folder of the toolchain's LLVM tools.
pub(crate) fn tools() -> Option<PathBuf> {
    let say = |a: &[&str]| run(Path::new("rustc"), a).map(|o| String::from_utf8(o).unwrap());
    let host = say(&["-vV"])?.lines().find_map(|l| l.strip_prefix("host: ").map(String::from))?;
    Some(PathBuf::from(say(&["--print", "sysroot"])?.trim()).join("lib/rustlib").join(host).join("bin")).filter(|b| b.join("llvm-objcopy").is_file())
}

/// Nothing if a file's three products are the tools'; else what differs.
fn differs(bin: &Path, file: &Path, dir: &Path) -> Vec<String> {
    let b = std::fs::read(file).unwrap();
    let (f, theirs) = (file.to_str().unwrap(), dir.join("theirs"));
    let (t, name) = (theirs.to_str().unwrap(), file.file_name().unwrap().to_string_lossy().into_owned());
    let mut bad = Vec::new();
    run(&bin.join("llvm-objcopy"), &["--strip-all", f, t]);
    let (ours, want) = (strip(&b).unwrap(), std::fs::read(&theirs).unwrap());
    if ours != want {
        bad.push(format!("{name}: strip: {} bytes, theirs {}, first other byte {:?}", ours.len(), want.len(), ours.iter().zip(&want).position(|(a, b)| a != b)));
    }
    run(&bin.join("llvm-objcopy"), &["-O", "binary", "--only-section=.text", f, t]);
    if only(&b, ".text").unwrap() != std::fs::read(&theirs).unwrap() {
        bad.push(format!("{name}: .text"));
    }
    let want = String::from_utf8(run(&bin.join("llvm-nm"), &["-n", "-C", "--defined-only", f]).unwrap()).unwrap();
    let ours = symbols(&b).unwrap();
    if ours != want {
        let first = ours.lines().zip(want.lines()).find(|(a, b)| a != b);
        bad.push(format!("{name}: symbols: {} lines, theirs {}, first other line {first:?}", ours.lines().count(), want.lines().count()));
    }
    bad
}

const PROGRAM: &str = r#"
#![no_std]
#![no_main]
use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { loop {} }
#[unsafe(no_mangle)] pub static TABLE: [u16; 5] = [1, 2, 3, 4, 5];
#[unsafe(no_mangle)] pub static COUNT: AtomicUsize = AtomicUsize::new(7);
#[unsafe(no_mangle)] pub static ZERO: AtomicUsize = AtomicUsize::new(0);
trait Say { fn say(&self) -> usize; }
impl Say for u8 { #[inline(never)] fn say(&self) -> usize { COUNT.fetch_add(*self as usize, Relaxed) } }
impl<T: Say> Say for [T] { #[inline(never)] fn say(&self) -> usize { self.iter().map(|x| x.say()).sum() } }
#[unsafe(no_mangle)] pub extern "C" fn _start() -> ! {
    unsafe { perhaps() };
    ZERO.store([1u8, 2].say() + TABLE[COUNT.load(Relaxed) % 5] as usize, Relaxed);
    loop {}
}
unsafe extern "C" { fn perhaps(); }
// A mangled name nested past the limit, an absolute symbol, a weak one, two at one address against the order of names, a weak one that is nowhere, a section
// of no size, and one that a script can leave out of every segment.
core::arch::global_asm!(
    ".globl marker", ".set marker, 0x1234", ".weak perhaps", ".globl zz, aa",
    "zz:", "aa:", "@DEEP@:", "perhaps: mov $nowhere, %eax", "ret", ".weak nowhere",
    ".section .edge,\"a\",@progbits", ".globl edge", "edge:",
    ".section .apart,\"a\",@progbits", ".globl apart", "apart: .byte 1, 2, 3", ".text", options(att_syntax),
);
"#;

/// `a::f::<&&&…u8>`, one level more than a name may have.
fn deep() -> String {
    format!("_RINvC1a1f{}hE", "R".repeat(499))
}

/// Small programs linked in the shapes the ring-3 link scripts give: with and without a script, packed pages, a stack.
#[test]
fn small_programs_come_out_as_the_tools_make_them() {
    let Some(bin) = tools() else { return crate::test_fetch::skipped("no llvm-objcopy in this toolchain (component llvm-tools)") };
    let dir = std::env::temp_dir().join(format!("elf-out-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (src, out) = (dir.join("p.rs"), dir.join("program"));
    std::fs::write(&src, PROGRAM.replace("@DEEP@", &deep())).unwrap();
    // The shape of crates/user-*/user-*-x86.ld: two loaded segments named by hand, the headers in neither.
    std::fs::write(dir.join("two.ld"), "ENTRY(_start) PHDRS { text PT_LOAD FLAGS(5); data PT_LOAD FLAGS(6); }\n\
        SECTIONS { . = 0x200000; .text : { *(.text .text.*) *(.rodata .rodata.*) } :text .edge : { KEEP(*(.edge)) } :text . = ALIGN(4096);\n\
        .data : { *(.data .data.*) BYTE(5) } :data .bss : { *(.bss .bss.*) } :data .apart : ALIGN(64) { KEEP(*(.apart)) } :NONE\n\
        /DISCARD/ : { *(.eh_frame* .note*) } }").unwrap();
    let script = format!("link-arg=-T{}", dir.join("two.ld").display());
    let mut bad = Vec::new();
    for flags in [
        vec!["link-arg=-nostdlib", "link-arg=-static", "relocation-model=static"],
        vec!["link-arg=-nostdlib", "link-arg=-static", "relocation-model=static", "link-arg=-Wl,-z,max-page-size=0x1000", "link-arg=-Wl,-z,stack-size=0x40000"],
        vec!["link-arg=-nostdlib", "link-arg=-static", "relocation-model=static", "link-arg=-Wl,-z,noseparate-code", "link-arg=-Wl,--build-id=sha1"],
        vec!["link-arg=-nostdlib", "link-arg=-static", "relocation-model=static", "link-arg=-Wl,-z,max-page-size=0x1000", &script],
    ] {
        let mut a = vec!["--edition", "2024", "-C", "panic=abort", "-C", "opt-level=1", "-g"];
        a.extend(flags.iter().flat_map(|f| ["-C", f]));
        a.extend(["-o", out.to_str().unwrap(), src.to_str().unwrap()]);
        let o = Command::new("rustc").args(&a).output().unwrap();
        assert!(o.status.success(), "{flags:?}: {}", String::from_utf8_lossy(&o.stderr));
        bad.extend(differs(&bin, &out, &dir).into_iter().map(|b| format!("{flags:?}: {b}")));
        let said = symbols(&std::fs::read(&out).unwrap()).unwrap();
        assert!(said.contains(" A marker\n") && said.contains(&format!(" t {}\n", deep())), "a symbol without a section, and a name past its room, written as it stands");
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Programs a build left somewhere: `UNAOS_ELF_OUT` names them, separated by `:`.
#[test]
fn built_programs_come_out_as_the_tools_make_them() {
    let Ok(files) = std::env::var("UNAOS_ELF_OUT") else { return crate::test_fetch::skipped("UNAOS_ELF_OUT names no built program") };
    let Some(bin) = tools() else { return crate::test_fetch::skipped("no llvm-objcopy in this toolchain (component llvm-tools)") };
    let dir = std::env::temp_dir().join(format!("elf-out-built-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut bad = Vec::new();
    let (mut n, mut most, mut foreign) = (0, (0, 0, 0), Vec::new());
    for f in files.split(':') {
        bad.extend(differs(&bin, Path::new(f), &dir));
        // What the names take, so that NAME is a measured bound.
        let b = std::fs::read(f).unwrap();
        let mut buf = vec![0u8; 1 << 20];
        for s in Image::read(&b).unwrap().symbols().unwrap().unwrap().iter().flatten() {
            match demangle(s.name, Limits { depth: 500, steps: 1 << 24 }, &mut buf) {
                Some(d) => most = (most.0.max(d.steps), most.1.max(d.depth), most.2.max(d.text.len())),
                None if s.name.starts_with(b"_Z") || s.name.starts_with(b"_R") || s.name.starts_with(b"?") => foreign.push(String::from_utf8_lossy(s.name).into_owned()),
                None => {}
            }
        }
        n += 1;
    }
    std::fs::remove_dir_all(&dir).unwrap();
    println!("{n} programs; the largest name takes {most:?} (steps, depth, bytes); mangled and not read: {foreign:?}");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    assert!(most.0 * 4 <= NAME.steps && most.1 * 4 <= NAME.depth && most.2 * 4 <= NAME_BYTES, "NAME has less than four times the room that is used");
}

/// A name past the room for names is written as it stands.
#[test]
fn a_name_past_its_room_stays_raw() {
    let mut buf = vec![0u8; NAME_BYTES];
    assert_eq!(demangle(deep().as_bytes(), NAME, &mut buf), None);
    assert!(demangle(b"_RNvC1a1f", NAME, &mut buf[..3]).is_none() && demangle(b"_RNvC1a1f", NAME, &mut buf[..4]).is_some());
}

#[test]
fn what_cannot_be_stripped_truly_is_refused() {
    let b = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    if !b.starts_with(b"\x7fELF\x02\x01") {
        return crate::test_fetch::skipped("this machine's programs are not little-endian ELF64");
    }
    // This program is dynamic: its .dynsym says in sh_info where its first global symbol is.
    assert!(strip(&b).unwrap_err().contains("sh_info"));
    assert_eq!(strip(b"MZ"), Err(Bad::NotElf64.to_string()));
    assert_eq!(symbols(&b[..64]), Err(Bad::Table.to_string()));
    assert_eq!(only(&b, ".nowhere"), Err("no section .nowhere".into()));
    let mut flat = b.clone();
    flat[40..48].fill(0);
    assert_eq!(strip(&flat), Err(Bad::NoSections.to_string()));
}

#[test]
fn names_that_end_one_another_share_their_bytes() {
    let (t, at) = name_table(&[b".text", b".rela.text", b".bss", b".tbss"]);
    assert_eq!(t, b"\0.rela.text\0.tbss\0.bss\0");
    assert_eq!(at, [6, 1, 18, 12]);
}
