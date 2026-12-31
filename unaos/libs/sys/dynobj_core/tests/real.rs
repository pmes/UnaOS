//! Real objects, built here by the installed compilers for Linux and checked against `readelf`'s
//! account of them. They are test input for the ELF core only: UnaOS never loads a Linux object.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use dynobj_core::*;

const PAGE: u64 = 4096;
const BIAS: u64 = 0x5555_0000_0000;
const MODULE: u64 = 0x1234_5678;
const DESCRIPTOR: u64 = 0x4321;

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
}

fn run(c: &mut Command) -> String {
    let out = c.output().unwrap_or_else(|e| panic!("{c:?}: {e}"));
    assert!(out.status.success(), "{c:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

/// What `rustc` makes of `source`.
fn rust(name: &str, args: &[&str], source: &str) -> PathBuf {
    let (from, to) = (folder().join(format!("{name}.rs")), folder().join(format!("lib{name}.so")));
    std::fs::write(&from, source).unwrap();
    let rustc = std::env::var("RUSTC").unwrap_or("rustc".into());
    run(Command::new(rustc)
        .args(args)
        .args(["--edition=2024", "-Copt-level=1"])
        .arg(&from)
        .arg("-o")
        .arg(&to));
    to
}

/// What clang and lld make of `source`, for either machine and with no library.
fn c(name: &str, target: &str, args: &[&str], source: &str) -> PathBuf {
    let (from, to) = (folder().join(format!("{name}.c")), folder().join(name));
    std::fs::write(&from, source).unwrap();
    let mut clang = Command::new("clang");
    clang.args([&format!("--target={target}"), "-nostdlib", "-fuse-ld=lld", "-O1", "-fPIC"]);
    run(clang.args(args).arg(&from).arg("-o").arg(&to));
    to
}

#[derive(Default)]
struct Fake {
    asked: Vec<String>,
}

fn fake_address(name: &str) -> u64 {
    0x7000_0000_0000 + u64::from(gnu_hash(name.as_bytes()))
}

impl Outside for Fake {
    fn symbol<M: Memory>(&mut self, name: Name<'_, M>) -> Option<u64> {
        self.asked.push(name.to_string());
        Some(fake_address(&name.to_string()))
    }
    fn tls_module(&mut self) -> Option<u64> {
        Some(MODULE)
    }
    fn tls_descriptor(&mut self, offset: u64) -> Option<[u64; 2]> {
        Some([DESCRIPTOR, offset])
    }
}

/// The numbers `readelf` prints are hexadecimal.
fn hex(s: &str) -> u64 {
    u64::from_str_radix(s, 16).unwrap_or_else(|_| panic!("not a number: {s}"))
}

struct Loaded {
    start: u64,
    memory: Vec<u8>,
    dynamic: Dynamic,
    done: Relocated,
    asked: Vec<String>,
}

fn load(path: &Path) -> Loaded {
    let file = std::fs::read(path).unwrap();
    let plan = Headers::parse(&file).unwrap().plan(file.len() as u64, PAGE).unwrap();
    assert!(plan.has_separate_pages());
    assert_eq!(plan.headers_address(), Some(plan.start));
    let mut memory = vec![0; plan.len as usize];
    for l in plan.loads() {
        let (to, from, n) =
            ((l.address - plan.start) as usize, l.offset as usize, l.file_len as usize);
        memory[to..to + n].copy_from_slice(&file[from..from + n]);
    }
    let mut image = Image { start: plan.start, bytes: &mut memory };
    let dynamic = Dynamic::parse(&plan, &image).unwrap();
    let mut fake = Fake::default();
    let done = dynamic.relocate(&mut image, BIAS, &mut fake).unwrap();
    Loaded { start: plan.start, memory, dynamic, done, asked: fake.asked }
}

impl Loaded {
    fn word(&self, at: u64) -> u64 {
        let at = (at - self.start) as usize;
        u64::from_le_bytes(self.memory[at..at + 8].try_into().unwrap())
    }

    /// Every dynamic symbol `readelf` lists is found, at its address, or found to be missing.
    fn check_symbols(&mut self, path: &Path) -> usize {
        let text = run(Command::new("readelf").args(["--dyn-syms", "-W"]).arg(path));
        let image = Image { start: self.start, bytes: &mut self.memory };
        let mut checked = 0;
        for line in text.lines() {
            let f: Vec<_> = line.split_whitespace().collect();
            let [number, value, _, kind, bind, _, section, name] = f[..] else { continue };
            if !number.ends_with(':') || number == "Num:" || bind == "LOCAL" {
                continue;
            }
            let name = name.split('@').next().unwrap();
            let found = self.dynamic.lookup(&image, name.as_bytes()).unwrap();
            if section == "UND" {
                assert_eq!(found, None, "{name}");
            } else {
                let found = found.unwrap_or_else(|| panic!("{name} not found"));
                assert_eq!(found.value, hex(value), "{name}");
                match kind {
                    "TLS" => assert!(found.address(BIAS).is_err()),
                    _ => assert_eq!(found.address(BIAS), Ok(BIAS + hex(value))),
                }
            }
            checked += 1;
        }
        assert_eq!(self.dynamic.lookup(&image, b"no such symbol").unwrap(), None);
        checked
    }

    /// Every relocation `readelf` lists has put the word there that the rules say.
    fn check_relocations(&self, path: &Path) -> usize {
        let text = run(Command::new("readelf").args(["-r", "-W"]).arg(path));
        let symbols = run(Command::new("readelf").args(["--dyn-syms", "-W"]).arg(path));
        let undefined: HashMap<String, bool> = symbols
            .lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>())
            .filter(|f| f.len() >= 8)
            .map(|f| (f[7].split('@').next().unwrap().to_owned(), f[6] == "UND"))
            .collect();
        let mut checked = 0;
        for line in text.lines() {
            let f: Vec<_> = line.split_whitespace().collect();
            let Some(kind) = f.get(2).filter(|k| k.starts_with("R_")) else {
                // The short form, which some versions list as plain addresses.
                continue;
            };
            let place = hex(f[0]);
            let is = self.word(place);
            let signed =
                |sign: &str, n: &str| if sign == "-" { hex(n).wrapping_neg() } else { hex(n) };
            // `value name + addend`, or the addend alone.
            let (value, name, addend) = match f[3..] {
                [value, name, sign, n] => (hex(value), Some(name), signed(sign, n)),
                [n] => {
                    (0, None, n.strip_prefix('-').map_or_else(|| hex(n), |n| hex(n).wrapping_neg()))
                }
                _ => panic!("{line}"),
            };
            let symbol = || {
                let name = name.unwrap().split('@').next().unwrap();
                if undefined[name] { fake_address(name) } else { BIAS + value }
            };
            let kind = kind.trim_start_matches("R_X86_64_").trim_start_matches("R_AARCH64_");
            let wanted = match kind {
                "RELATIVE" | "RELATIV" => BIAS.wrapping_add(addend),
                "GLOB_DAT" | "JUMP_SLOT" | "JUMP_SLO" | "64" | "ABS64" => {
                    symbol().wrapping_add(addend)
                }
                "DTPMOD64" => MODULE,
                "DTPOFF64" => value.wrapping_add(addend),
                "TLSDESC" => {
                    assert_eq!(self.word(place + 8), value.wrapping_add(addend), "{line}");
                    DESCRIPTOR
                }
                _ => panic!("{line}"),
            };
            assert_eq!(is, wanted, "{line}");
            checked += 1;
        }
        checked
    }
}

#[test]
fn a_proc_macro() {
    let source = r#"
        extern crate proc_macro;
        use proc_macro::TokenStream;
        thread_local!(static N: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) });
        #[proc_macro] pub fn one(t: TokenStream) -> TokenStream { N.with(|n| n.borrow_mut().push(1)); t }
        #[proc_macro_derive(Two)] pub fn two(_: TokenStream) -> TokenStream { "impl X {}".parse().unwrap() }
    "#;
    let path = rust("a_macro", &["--crate-type=proc-macro"], source);
    let mut o = load(&path);
    let symbols = o.check_symbols(&path);
    let relocations = o.check_relocations(&path);
    assert_eq!(relocations as u64, o.done.relative + o.done.symbol + o.done.tls);
    assert!(o.done.relative > 100 && o.done.tls > 0, "{:?}", o.done);
    // The one symbol it is all about: a slice of two entries, relocated.
    let text = run(Command::new("readelf").args(["--dyn-syms", "-W"]).arg(&path));
    let name =
        text.split_whitespace().find(|w| w.starts_with("__rustc_proc_macro_decls_")).unwrap();
    let image = Image { start: o.start, bytes: &mut o.memory };
    let found = o.dynamic.lookup(&image, name.as_bytes()).unwrap().unwrap();
    let needed: Vec<_> = o.dynamic.needed(&image).map(|n| n.to_string()).collect();
    assert!(needed.contains(&"libc.so.6".to_owned()), "{needed:?}");
    let run_at = o.dynamic.initialisers(&image, BIAS).collect::<Result<Vec<_>, _>>().unwrap();
    assert!(run_at.iter().all(|f| (BIAS..BIAS + o.memory.len() as u64).contains(f)), "{run_at:x?}");
    let (list, count) = (o.word(found.value), o.word(found.value + 8));
    assert_eq!(count, 2);
    assert!((BIAS..BIAS + o.memory.len() as u64).contains(&list));
    assert!(o.asked.iter().any(|n| n == "__tls_get_addr"));
    println!("proc macro: {symbols} symbols, {:?}, {} initialisers", o.done, run_at.len());
}

#[test]
fn a_cdylib_and_a_dylib() {
    let source = r#"
        #[unsafe(no_mangle)] pub extern "C" fn twice(n: i32) -> i32 { n * 2 }
        #[unsafe(no_mangle)] pub static NUMBERS: [&i32; 2] = [&7, &8];
        #[unsafe(no_mangle)] pub static mut ZEROS: [u8; 9000] = [0; 9000];
        pub fn say() { println!("{:?}", std::env::args()); }
    "#;
    for (name, kind) in [("a_cdylib", "--crate-type=cdylib"), ("a_dylib", "--crate-type=dylib")] {
        let path = rust(name, &[kind], source);
        let mut o = load(&path);
        let symbols = o.check_symbols(&path);
        assert!(o.check_relocations(&path) > 100);
        println!("{name}: {symbols} symbols, {:?}", o.done);
    }
}

const OBJECT: &str = r#"
    extern int outside(int);
    extern int maybe(void) __attribute__((weak));
    __thread int counter = 5;
    static __thread char room[100];
    static volatile int hidden = 3;
    volatile int *table[] = { &hidden, &hidden + 1, 0 };
    int (*calls[])(int) = { outside };
    int many[4000];
    int count(int n) { room[n]++; counter += n; return outside(counter) + room[n + 1] + (maybe ? maybe() : 0); }
    __attribute__((constructor)) static void first(void) { hidden = 4; }
"#;

const MACHINES: [(&str, &str); 2] = [("x86", "x86_64-linux-gnu"), ("arm", "aarch64-linux-gnu")];

#[test]
fn an_object_in_c_for_both_machines_and_both_tables_of_names() {
    for (short, target) in MACHINES {
        for table in ["gnu", "sysv"] {
            let style = format!("-Wl,--hash-style={table}");
            let path =
                c(&format!("object-{short}-{table}.so"), target, &["-shared", &style], OBJECT);
            let mut o = load(&path);
            assert!(o.check_symbols(&path) >= 6);
            assert!(o.check_relocations(&path) >= 6);
            assert!(o.done.tls > 0);
            let image = Image { start: o.start, bytes: &mut o.memory };
            assert_eq!(o.dynamic.initialisers(&image, BIAS).count(), 1);
            println!("{target}, {table}: {:?}, asked for {:?}", o.done, o.asked);
        }
    }
}

#[test]
fn the_short_form_of_relocations_does_the_same() {
    for (short, target) in MACHINES {
        let build = |name: &str, form: &str| {
            let form = format!("-Wl,--pack-dyn-relocs={form}");
            // Their addresses differ by the size of the tables, so compare what the words point at.
            let path = c(&format!("{name}-{short}.so"), target, &["-shared", &form], OBJECT);
            let mut o = load(&path);
            let image = Image { start: o.start, bytes: &mut o.memory };
            let at = |n: &[u8]| o.dynamic.lookup(&image, n).unwrap().unwrap().value;
            let (table, many) = (at(b"table"), at(b"many"));
            let _ = image;
            (o.done, many.wrapping_sub(o.word(table) - BIAS), o.word(table + 8) - o.word(table))
        };
        let (long, short) = (build("long", "none"), build("short", "relr"));
        assert_eq!(long.0, short.0);
        assert_eq!((long.2, short.2), (4, 4));
        assert!(short.0.relative >= 2 && short.1 < 0x10000);
    }
}

const PROGRAM: &str = r#"
    static int x = 1;
    static int *words[200] = { &x, &x };
    static __thread int t = 3;
    int *at(int n) { return words[n]; }
    __attribute__((weak)) void _start(void) { t = *at(1); words[t] = &t; for (;;) ; }
"#;

#[test]
fn a_static_pie_as_a_kernel_loads_it() {
    for (short, target) in MACHINES {
        for form in ["none", "relr"] {
            let args = ["-static-pie", &format!("-Wl,--pack-dyn-relocs={form}")];
            let file =
                std::fs::read(c(&format!("pie-{short}-{form}"), target, &args, PROGRAM)).unwrap();
            let plan = Headers::parse(&file).unwrap().plan(file.len() as u64, PAGE).unwrap();
            assert!(!plan.headers().file.fixed && !plan.interpreter);
            assert_eq!((plan.start, plan.headers_address()), (0, Some(0)));
            let mut words = Vec::new();
            let check = relocate_program(&file, PAGE, BIAS, |_, _| true).unwrap();
            let done = relocate_program(&file, PAGE, BIAS, |at, w| {
                words.push((at, w));
                true
            });
            assert_eq!(done, Ok(check));
            assert_eq!(check.relative as usize, words.len());
            assert!(
                words.len() >= 2 && words.iter().all(|w| (BIAS..BIAS + plan.len).contains(&w.1))
            );
            let refused = relocate_program(&file, PAGE, BIAS, |_, _| false);
            assert_eq!(refused, Err(Error::PutRefused(words[0].0)));
            if form == "none" {
                wrong_relocations(&file, words[0].0);
            }
        }
        // A shared object asks for more than a program may.
        let object = folder().join(format!("asks-{short}.so"));
        let object = c(object.file_name().unwrap().to_str().unwrap(), target, &["-shared"], OBJECT);
        let refused = relocate_program(&std::fs::read(object).unwrap(), PAGE, BIAS, |_, _| true);
        assert!(matches!(refused, Err(Error::Relocation(_))), "{refused:?}");
    }
    // This test itself is a program that wants a dynamic linker.
    let me = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    assert_eq!(relocate_program(&me, PAGE, BIAS, |_, _| true), Err(Error::Interpreter));
}

/// Spoils the relative relocation of the word at `place` in each way that has an error of its own.
fn wrong_relocations(file: &[u8], place: u64) {
    let kind: u64 = match Headers::parse(file).unwrap().file.machine {
        Machine::X86_64 => 8,
        Machine::Aarch64 => 1027,
    };
    let entry = [place.to_le_bytes(), kind.to_le_bytes()].concat();
    let at = file.windows(16).position(|w| w == entry).unwrap();
    let with = |place: u64, info: u64| {
        let mut file = file.to_vec();
        file[at..at + 16].copy_from_slice(&[place.to_le_bytes(), info.to_le_bytes()].concat());
        relocate_program(&file, PAGE, BIAS, |_, _| true)
    };
    assert!(with(place, kind).is_ok());
    assert_eq!(with(place, 5 << 32 | kind), Err(Error::RelativeSymbol(5)));
    assert_eq!(with(place, 5 << 32 | 99), Err(Error::Relocation(99)));
    // The file header is in the first segment, which is only for reading.
    assert_eq!(with(8, kind), Err(Error::ReadOnlyTarget(8)));
    assert_eq!(with(1 << 40, kind), Err(Error::Memory(1 << 40)));
    assert_eq!(with(u64::MAX, kind), Err(Error::Memory(u64::MAX)));
}

/// Goes through all there is to ask of a file. Whatever comes out, it comes back.
fn everything(file: &[u8], memory: &mut Vec<u8>) -> bool {
    let checked = relocate_program(file, PAGE, BIAS, |_, _| true).is_ok();
    let Ok(plan) = Headers::parse(file).and_then(|h| h.plan(file.len() as u64, PAGE)) else {
        return checked;
    };
    if plan.len > 1 << 20 {
        // No memory for it here. A kernel asks its questions of the file, so ask those.
        let mut m = File { plan: &plan, bytes: file, put: |_, _| true };
        if let Ok(d) = Dynamic::parse(&plan, &m) {
            let _ = d.lookup(&m, b"count");
            let _ = d.relocate(&mut m, BIAS, &mut Fake::default());
        }
        return checked;
    }
    memory.clear();
    memory.resize(plan.len as usize, 0);
    for l in plan.loads() {
        let (to, from) = ((l.address - plan.start) as usize, l.offset as usize);
        let n = l.file_len as usize;
        memory[to..to + n].copy_from_slice(&file[from..from + n]);
    }
    let mut image = Image { start: plan.start, bytes: memory };
    if let Ok(d) = Dynamic::parse(&plan, &image) {
        for name in [&b"count"[..], b"many", b"nothing"] {
            let _ = d.lookup(&image, name);
        }
        let _ = d.relocate(&mut image, BIAS, &mut Fake::default());
        let _ = d.needed(&image).map(|n| n.to_string().len()).sum::<usize>();
        let _ = d.initialisers(&image, BIAS).chain(d.finalisers(&image, BIAS)).count();
    }
    checked
}

/// The bound on work is the length of the file, not the memory it says it needs.
#[test]
fn a_file_that_asks_for_endless_zeros_is_soon_answered() {
    for table in ["gnu", "sysv"] {
        let style = format!("-Wl,--hash-style={table}");
        let args = ["-shared", &style];
        let mut file =
            std::fs::read(c(&format!("endless-{table}.so"), MACHINES[0].1, &args, OBJECT)).unwrap();
        let plan = Headers::parse(&file).unwrap().plan(file.len() as u64, PAGE).unwrap();
        let headers: Vec<_> = plan.headers().segments().collect();
        let last = headers.iter().rposition(|s| s.kind == 1).unwrap();
        // All of the last segment is zeros without end, and there the table of names is.
        let d = plan.dynamic.clone().unwrap();
        let l =
            plan.loads().find(|l| (l.address..l.address + l.file_len).contains(&d.start)).unwrap();
        let from = (l.offset + d.start - l.address) as usize;
        let zeros = headers[last].address + headers[last].file_len + 64;
        file[64 + 56 * last + 40..][..8].copy_from_slice(&(1u64 << 62).to_le_bytes());
        let tag: u64 = if table == "gnu" { 0x6fff_fef5 } else { 4 };
        let bytes = file.clone();
        let at = (from..).step_by(16).find(|&i| bytes[i..i + 8] == tag.to_le_bytes()).unwrap();
        file[at + 8..at + 16].copy_from_slice(&zeros.to_le_bytes());
        everything(&file, &mut Vec::new());
        // The same with a table that is itself in order: one bucket, all in the filter.
        let mut table_bytes = [0u8; 40];
        table_bytes[..4].copy_from_slice(&1u32.to_le_bytes());
        table_bytes[4..8].copy_from_slice(&1u32.to_le_bytes());
        table_bytes[8..12].copy_from_slice(&1u32.to_le_bytes());
        table_bytes[16..24].fill(0xff);
        table_bytes[24..28].copy_from_slice(&1u32.to_le_bytes());
        let end = (headers[last].offset + headers[last].file_len) as usize - 28;
        file[end..end + 28].copy_from_slice(&table_bytes[..28]);
        let place = headers[last].address + headers[last].file_len - 28;
        file[at + 8..at + 16].copy_from_slice(&place.to_le_bytes());
        everything(&file, &mut Vec::new());
    }
}

/// Damaged files. Overflow checks are on in a test build, so a sum that wraps unseen is a failure.
#[test]
fn damaged_files_are_answered_and_never_panic() {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut memory = Vec::new();
    let (mut accepted, mut all) = (0, 0);
    let mut worst = std::time::Duration::ZERO;
    for (short, target) in MACHINES {
        for (name, args, source) in [
            ("bad-object", &["-shared", "-Wl,--hash-style=sysv", "-s"][..], OBJECT),
            ("bad-gnu", &["-shared", "-Wl,--hash-style=gnu", "-s"], OBJECT),
            ("bad-pie", &["-static-pie", "-Wl,--pack-dyn-relocs=relr", "-s"], PROGRAM),
        ] {
            let good = std::fs::read(c(&format!("{name}-{short}"), target, args, source)).unwrap();
            let h = Headers::parse(&good).unwrap();
            // The bytes that say something: headers, and everything up to the end of the dynamic section.
            let plan = h.plan(good.len() as u64, PAGE).unwrap();
            let d = plan.dynamic.clone().unwrap();
            let l = plan
                .loads()
                .find(|l| (l.address..l.address + l.file_len).contains(&d.start))
                .unwrap();
            let end = (l.offset + d.end - l.address) as usize;
            for cut in (0..good.len()).step_by(37) {
                everything(&good[..cut], &mut memory);
            }
            let odd =
                [0, 1, 7, 8, 0xff, 0x7fff_ffff, u64::MAX, u64::MAX - 7, 1 << 63, 1 << 40, 4096];
            for _ in 0..4_000 {
                let mut bad = good.clone();
                for _ in 0..1 + random() % 3 {
                    // Half of them in the headers and half anywhere that matters.
                    let area = if random() % 2 == 0 { 64 + 56 * 12 } else { end };
                    let at = (random() as usize % area) & !7;
                    let value = match random() % 4 {
                        0 => odd[random() as usize % odd.len()],
                        1 => random(),
                        2 => random() % good.len() as u64,
                        _ => {
                            let was = u64::from_le_bytes(bad[at..at + 8].try_into().unwrap());
                            was ^ 1 << (random() % 64)
                        }
                    };
                    bad[at..at + 8].copy_from_slice(&value.to_le_bytes());
                }
                let start = std::time::Instant::now();
                accepted += usize::from(everything(&bad, &mut memory));
                worst = worst.max(start.elapsed());
                all += 1;
            }
        }
    }
    println!("{all} damaged files, {accepted} still loadable as programs, the slowest {worst:?}");
    assert!(accepted < all && worst.as_secs() < 5);
}
