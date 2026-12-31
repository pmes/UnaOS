// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFELFS (LEDGER SR2187): `builder user-elfs [--print] [NAME...]` builds the x86 ring-3 programs of the media from one table:
// target/<NAME>-X86.ELF, their symbols in target/APPS/<NAME>.syms, target/hello.bin and target/witness-owners.txt.
//
// The only program it starts is cargo, once for each, with the folder, RUSTFLAGS and arguments arroyo's functions gave it
// (builder/recorded/ holds those lines and what records them). It names no linker: cargo's own configuration does. What
// LLVM's tools, rustc, Python and una-res were started for is done here (elf_out.rs, witness_owners.rs, the una-res
// library), and so is the check of its first instructions (entry_check.rs).
//
// No knob changes a line. A program is written only when it has passed every check, and the old one goes first, so what
// stands in target/ after a refusal is no older build's.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{elf_out, entry_check, witness_owners};
use elf_core::sections::Image;
use elf_core::{PT_GNU_STACK, PT_LOAD};
use una_abi::{USER_FIXED_WINDOW_BYTES, USER_STACK_DEFAULT, USER_STACK_MAX, USER_WINDOW_BYTES, USER_XWIN_VA_X86};

type Res<T> = Result<T, String>;

struct Program {
    /// The product is `<name>-X86.ELF`.
    name: &'static str,
    /// The folder below crates/, and the name of its program.
    krate: &'static str,
    features: &'static str,
    /// It asks for a stack of 256 KiB (the ones linked in the ELF window).
    stack: bool,
    /// It is built more than once, with other features: each has a target folder of its own.
    apart: bool,
}

const fn small(name: &'static str, krate: &'static str) -> Program {
    Program { name, krate, features: "", stack: false, apart: false }
}
const fn app(name: &'static str, krate: &'static str, features: &'static str) -> Program {
    Program { name, krate, features, stack: true, apart: false }
}
const fn vug(name: &'static str, features: &'static str) -> Program {
    Program { name, krate: "user-vug", features, stack: false, apart: true }
}

/// The programs of the media, in the order arroyo builds them.
const PROGRAMS: [Program; 17] = [
    small("STAT", "user-stat"),
    vug("VUG", ""),
    vug("VUGC", "pinlo"),
    vug("VUGX", "pinhi"),
    vug("VUGK", "kvug"),
    small("PULSE", "user-pulse"),
    app("LUMEN", "user-lumen", "cryptocore"),
    app("MIDDEN", "user-midden", ""),
    app("UNA", "user-una", ""),
    app("AETHER", "user-aether", ""),
    app("STRIA", "user-stria", ""),
    app("NET", "user-net", "cryptocore"),
    app("DIAG", "user-diag", "cryptocore"),
    app("HOLOCRON", "user-holocron", ""),
    small("PREFS", "user-prefs"),
    app("BIG", "user-big", ""),
    app("MICRING3", "user-micring3", ""),
];
/// The flat program, copied out of an ELF by its `.text`.
const HELLO: &str = "HELLO";
const HELLO_CRATE: &str = "user-blob-x86";
/// `mov rax, 1`: the kernel enters the copy at its first byte.
const HELLO_START: [u8; 4] = [0x48, 0xC7, 0xC0, 0x01];
const EM_X86_64: u16 = 62;

/// One start of cargo.
#[derive(Debug, PartialEq)]
struct Line {
    dir: PathBuf,
    rustflags: String,
    args: Vec<String>,
}

impl Line {
    /// Folder, RUSTFLAGS, program, arguments, separated by tabs, as builder/recorded/ writes a start.
    fn show(&self) -> String {
        format!("{}\t{}\tcargo\t{}", self.dir.display(), self.rustflags, self.args.join("\t"))
    }
}

fn strings(s: &[&str]) -> Vec<String> {
    s.iter().map(|s| s.to_string()).collect()
}

impl Program {
    fn line(&self, unaos: &Path) -> Line {
        let dir = unaos.join("crates").join(self.krate);
        let mut rustflags = format!("-C link-arg=-T{}/{}-x86.ld -C link-arg=-z -C link-arg=max-page-size=0x1000", dir.display(), self.krate);
        if self.stack {
            rustflags += " -C link-arg=-z -C link-arg=stack-size=0x40000";
        }
        let mut args = strings(&["build", "--release", "-Z", "json-target-spec", "--target"]);
        args.push(unaos.join("x86_64-unknown-none.json").display().to_string());
        if self.apart {
            args.extend(["--target-dir".to_string(), self.own_target(&dir).display().to_string()]);
        }
        if !self.features.is_empty() {
            args.extend(strings(&["--features", self.features]));
        }
        Line { dir, rustflags, args }
    }
    fn own_target(&self, dir: &Path) -> PathBuf {
        dir.join("target").join(if self.features.is_empty() { "x86".into() } else { format!("x86-{}", self.features) })
    }
    fn linked(&self, unaos: &Path, shared: Option<&OsStr>) -> PathBuf {
        let dir = unaos.join("crates").join(self.krate);
        let target = if self.apart { self.own_target(&dir) } else { target_of(&dir, shared) };
        target.join("x86_64-unknown-none/release").join(self.krate)
    }
}

fn hello_line(unaos: &Path) -> Line {
    let dir = unaos.join("crates").join(HELLO_CRATE);
    let rustflags = format!("-C link-arg=-T{}/{HELLO_CRATE}.ld", dir.display());
    Line { dir, rustflags, args: strings(&["build", "--release", "-Z", "json-target-spec"]) }
}

/// CARGO_TARGET_DIR, which cargo reads for itself.
fn shared() -> Option<OsString> {
    std::env::var_os("CARGO_TARGET_DIR").filter(|d| !d.is_empty())
}
/// Where cargo puts what it builds in `dir` when no --target-dir says so.
fn target_of(dir: &Path, shared: Option<&OsStr>) -> PathBuf {
    dir.join(shared.unwrap_or(OsStr::new("target")))
}

fn run(l: &Line, what: &str) -> Res<()> {
    println!("⚡ {what}: cargo {}", l.args.join(" "));
    let s = Command::new("cargo").args(&l.args).current_dir(&l.dir).env("RUSTFLAGS", &l.rustflags).status();
    match s {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("cargo ended with {s}")),
        Err(e) => Err(format!("cargo did not start: {e}")),
    }
}

fn read(p: &Path) -> Res<Vec<u8>> {
    std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))
}
fn write(p: &Path, b: &[u8]) -> Res<()> {
    std::fs::write(p, b).map_err(|e| format!("{}: {e}", p.display()))
}
fn remove(p: &Path) -> Res<()> {
    match std::fs::remove_file(p) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{}: {e}", p.display())),
        _ => Ok(()),
    }
}

/// RING3WIN: the image fits the ring-3 window it is linked for. What it needs, or that and the refusal.
fn window(elf: &[u8]) -> Res<String> {
    let im = Image::read(elf).map_err(|b| b.to_string())?;
    if im.machine() != EM_X86_64 {
        return Err(format!("built for machine {}, not x86-64 (62)", im.machine()));
    }
    if elf.len() as u64 > USER_WINDOW_BYTES {
        return Err(format!("{} bytes > USER_WINDOW_BYTES ({USER_WINDOW_BYTES})", elf.len()));
    }
    let loads = || im.segments().filter(|s| s.kind == PT_LOAD);
    let lo = loads().map(|s| s.vaddr).min().ok_or("no loaded segment")?;
    let hi = loads().map(|s| s.vaddr + s.memsz).max().unwrap_or(lo);
    let span = hi - lo;
    let (fits, said) = if lo >= USER_XWIN_VA_X86 {
        let asked = im.segments().filter(|s| s.kind == PT_GNU_STACK).last().map_or(0, |s| s.memsz);
        let stack = if asked == 0 { USER_STACK_DEFAULT } else { asked.checked_next_multiple_of(4096).ok_or("a stack past the end of numbers")? };
        let need = (hi - USER_XWIN_VA_X86).saturating_add(stack).saturating_add(4096); // and a guard page
        (need <= USER_WINDOW_BYTES && stack <= USER_STACK_MAX, format!("model=elf span={span} stack={stack} need={need} cap={USER_WINDOW_BYTES}"))
    } else {
        (span <= USER_FIXED_WINDOW_BYTES, format!("model=fixed span={span} cap={USER_FIXED_WINDOW_BYTES}"))
    };
    if fits { Ok(said) } else { Err(format!("does not fit its ring-3 window: {said}")) }
}

/// A linked program made ready for the media: stripped, checked, stamped with its resources if it has any.
fn finish(name: &str, linked: &[u8], res: Option<&Path>, build: Option<&str>) -> Res<(Vec<u8>, String)> {
    let elf = elf_out::strip(linked)?;
    let said = format!("{} B file, {}", elf.len(), window(&elf)?);
    let (seen, runs) = entry_check::check(name, &elf);
    if !runs {
        return Err(format!("cannot run at its entry:\n{seen}"));
    }
    let said = format!("{said}\n{}", seen.trim_end());
    let Some(res) = res else { return Ok((elf, said)) };
    let stamped = una_res::stamp(&elf, &una_res::build_block(res, build)?)?;
    let said = format!("{said}, stamped {} B", stamped.len());
    Ok((stamped, said))
}

fn build(unaos: &Path, p: &Program) -> Res<()> {
    let target = unaos.join("target");
    let (elf, syms) = (target.join(format!("{}-X86.ELF", p.name)), target.join("APPS").join(format!("{}.syms", p.name)));
    remove(&elf)?;
    remove(&syms)?;
    if p.name == "DIAG" {
        println!("{}", witness_owners::write(unaos, &target.join("witness-owners.txt"))?);
    }
    run(&p.line(unaos), p.name)?;
    let linked = read(&p.linked(unaos, shared().as_deref()))?;
    write(&syms, elf_out::symbols(&linked)?.as_bytes())?;
    let res = unaos.join("crates").join(p.krate).join("res");
    let sha = std::env::var("UNAOS_GIT_SHA").ok();
    let (bytes, said) = finish(&format!("{}-X86.ELF", p.name), &linked, res.is_dir().then_some(&res), sha.as_deref())?;
    write(&elf, &bytes)?;
    println!("   {}-X86.ELF: {said}", p.name);
    Ok(())
}

fn hello(linked: &[u8]) -> Res<Vec<u8>> {
    let flat = elf_out::only(linked, ".text")?;
    if flat.starts_with(&HELLO_START) { Ok(flat) } else { Err(format!("does not start with _start (mov rax,#1); first bytes {:02x?}", &flat[..flat.len().min(4)])) }
}

fn build_hello(unaos: &Path) -> Res<()> {
    let bin = unaos.join("target/hello.bin");
    remove(&bin)?;
    run(&hello_line(unaos), HELLO)?;
    let linked = target_of(&unaos.join("crates").join(HELLO_CRATE), shared().as_deref()).join("x86_64-unknown-none/release").join(HELLO_CRATE);
    let flat = hello(&read(&linked)?)?;
    write(&bin, &flat)?;
    println!("   hello.bin: {} B", flat.len());
    Ok(())
}

/// The named programs, or all with none named.
fn chosen(names: &[String]) -> Res<(bool, Vec<&'static Program>)> {
    if let Some(n) = names.iter().find(|n| *n != HELLO && !PROGRAMS.iter().any(|p| p.name == *n)) {
        return Err(format!("no program {n}; there are {HELLO} {}", PROGRAMS.map(|p| p.name).join(" ")));
    }
    let want = |n: &str| names.is_empty() || names.iter().any(|m| m == n);
    Ok((want(HELLO), PROGRAMS.iter().filter(|p| want(p.name)).collect()))
}

fn all(unaos: &Path, names: &[String], print: bool) -> Res<()> {
    let (with_hello, programs) = chosen(names)?;
    if print {
        with_hello.then(|| println!("{}", hello_line(unaos).show()));
        programs.iter().for_each(|p| println!("{}", p.line(unaos).show()));
        return Ok(());
    }
    std::fs::create_dir_all(unaos.join("target/APPS")).map_err(|e| format!("target/APPS: {e}"))?;
    if with_hello {
        build_hello(unaos).map_err(|e| format!("{HELLO}: {e}"))?;
    }
    programs.iter().try_for_each(|p| build(unaos, p).map_err(|e| format!("{}: {e}", p.name)))
}

/// `builder user-elfs [--print] [NAME...]`: true if this was that command.
pub fn command() -> bool {
    let mut a: Vec<String> = std::env::args().skip(1).collect();
    if a.first().map(String::as_str) != Some("user-elfs") {
        return false;
    }
    a.remove(0);
    let print = a.iter().any(|a| a == "--print");
    a.retain(|a| a != "--print");
    let done = Path::new("..").canonicalize().map_err(|e| format!("..: {e}")).and_then(|u| all(&u, &a, print));
    if let Err(e) = done {
        eprintln!("user-elfs: {e}");
        std::process::exit(1);
    }
    true
}

#[cfg(test)]
#[path = "user_elfs_tests.rs"]
mod tests;
