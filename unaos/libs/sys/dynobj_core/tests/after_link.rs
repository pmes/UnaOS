//! Against the tools whose results these are to be: those that rustup puts beside rustc
//! (`llvm-tools`), on a program that rustc makes here. `AFTER_LINK=<file>:<file>` adds programs.
use std::path::PathBuf;
use std::process::Command;

use dynobj_core::{demangle, flat, strip, symbols};

fn output(command: &mut Command) -> Vec<u8> {
    let out = command.output().unwrap();
    assert!(out.status.success(), "{command:?}: {}", String::from_utf8_lossy(&out.stderr));
    out.stdout
}

const PROGRAM: &str = r#"
trait Shape { fn area(&self) -> u64; }
struct Square<const N: u64>(u8);
impl<const N: u64> Shape for Square<N> {
    #[inline(never)]
    fn area(&self) -> u64 { N * u64::from(self.0) }
}
#[inline(never)]
fn call(f: &dyn for<'a> Fn(&'a [Box<dyn Shape + Send>]) -> u64, on: &[Box<dyn Shape + Send>]) -> u64 { f(on) }
static mut COUNT: [u64; 999] = [0; 999];
fn main() {
    fn größe(all: &[Box<dyn Shape + Send>]) -> u64 { all.iter().map(|s| s.area()).sum() }
    let all: Vec<Box<dyn Shape + Send>> = vec![Box::new(Square::<7>(3)), Box::new(Square::<{ u64::MAX }>(0))];
    unsafe { COUNT[all.len()] = call(&größe, &all) }
    std::thread::spawn(|| println!("{}", unsafe { COUNT[2] })).join().unwrap();
}
"#;

#[test]
fn same_as_llvm() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let rustc = || Command::new(std::env::var("RUSTC").unwrap_or("rustc".into()));
    let text = |c: &mut Command| String::from_utf8(output(c)).unwrap();
    let host = text(rustc().arg("-vV")).lines().find_map(|l| Some(l.strip_prefix("host: ")?.to_owned()));
    let sysroot = text(rustc().args(["--print", "sysroot"]));
    let tools = PathBuf::from(sysroot.trim()).join("lib/rustlib").join(host.unwrap()).join("bin");

    let source = folder.join("after_link.rs");
    std::fs::write(&source, PROGRAM).unwrap();
    let program = folder.join("after_link");
    output(rustc().args(["--edition=2024", "-Cdebuginfo=1", "-Csymbol-mangling-version=v0"]).args([
        source.as_os_str(),
        "-o".as_ref(),
        program.as_os_str(),
    ]));
    let more = std::env::var("AFTER_LINK").unwrap_or_default();
    let more = more.split(':').filter(|f| !f.is_empty()).map(PathBuf::from);
    for program in std::iter::once(program).chain(more) {
        let file = std::fs::read(&program).unwrap();
        let by_llvm = |arguments: &[&str]| {
            let to = folder.join("by-llvm");
            output(Command::new(tools.join("llvm-objcopy")).args(arguments).arg(&program).arg(&to));
            std::fs::read(to).unwrap()
        };
        let same = |what, ours: Vec<u8>, theirs: Vec<u8>| {
            let at = ours.iter().zip(&theirs).position(|(a, b)| a != b);
            let lens = (ours.len(), theirs.len());
            assert!(ours == theirs, "{what} {}: {lens:?}, first difference {at:x?}", program.display());
            println!("{what} {}: {} bytes, the same", program.display(), ours.len());
        };
        same("strip", strip(&file).unwrap(), by_llvm(&["--strip-all"]));
        same("text", flat(&file, Some(b".text")).unwrap(), by_llvm(&["-O", "binary", "--only-section=.text"]));
        same("flat", flat(&file, None).unwrap(), by_llvm(&["-O", "binary"]));
        let nm = output(Command::new(tools.join("llvm-nm")).args(["-n", "-C", "--defined-only"]).arg(&program));
        same("symbols", symbols(&file).unwrap().into_bytes(), nm);
    }
}

#[test]
fn names() {
    let is = |symbol, name: &str| assert_eq!(demangle(symbol), name);
    is("memcpy", "memcpy");
    is("_RNvC1a1b", "a::b");
    is("_RNvC1a1b.llvm.12", "a::b (.llvm.12)");
    is("_RNCNvC1a1bs_0", "a::b::{closure#1}");
    is("_RNvCs4nmtawM4xX8_1gu9gre_6ka8i", "g::größe");
    is("_RNvNtCs4nmtawM4xX8_1gu7_1lqs71du8x__9_1ra", "g::東京::x_ü_9");
    is("_RINvC1a1bKj2a_Kb1_Kc61_E", "a::b::<42, true, 'a'>");
    is("_RINvC1a1bDG_INtC1f2FnTRL0_eEEEL_E", "a::b::<dyn for<'a> f::Fn<(&'a str,)>>");
    // Not right: cut short, a reference to what comes later, a type of no known letter.
    for wrong in ["_R", "_RNvC1a", "_RNvC1a9b", "_RNvB9_1b", "_RINvC1a1bgE", "_RYYYYYYYYYY"] {
        is(wrong, wrong);
    }
}
