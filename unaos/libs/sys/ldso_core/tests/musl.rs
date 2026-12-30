// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// LDSOMUSL (SR2206): the musl build of rustc and cargo, which is what UnaOS stages, under `ldrun`. The payload is not in the tree and is never
// fetched here: UNAOS_MUSL_TOOLCHAIN names a folder that holds the three archives of one date unpacked (rustc-, rust-std- and
// cargo-nightly-x86_64-unknown-linux-musl). Without it, or without clang, ld.lld and gcc, this is NOT RUN. musl's libc.a is relinked by
// fixtures/dyn/build.sh, as arroyo does it. All it writes is in a folder of its own, removed at the end.
#[path = "../../../test_fetch.rs"]
mod test_fetch;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const TRI: &str = "x86_64-unknown-linux-musl";

struct Bench {
    root: PathBuf,
    payload: PathBuf,
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Bench {
    fn at(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn put(&self, name: &str, text: &str) {
        std::fs::create_dir_all(self.at(name).parent().unwrap()).unwrap();
        std::fs::write(self.at(name), text).unwrap();
    }

    /// The host has no musl loader, so what one program starts as another is a script that puts `ldrun` in front.
    fn script(&self, name: &str, program: &str, more: &str) {
        let q = |p: &Path| format!("'{}'", p.display());
        self.put(name, &format!("#!/bin/sh\nexec {} -L {} {} {more}\"$@\"\n", q(Path::new(env!("CARGO_BIN_EXE_ldrun"))), q(&self.at("dyn")), q(&self.payload.join(program))));
        std::fs::set_permissions(self.at(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn command(&self, prog: &str, args: &[&str]) -> Command {
        let mut c = Command::new(self.at("bin").join(prog));
        c.args(args).current_dir(self.at("job")).env_clear().env("PATH", format!("{}:/usr/bin:/bin", self.at("bin").display()));
        c.env("HOME", self.at("job")).env("TMPDIR", self.at("job")).env("CARGO_NET_OFFLINE", "true");
        c
    }

    fn run(&self, prog: &str, args: &[&str]) -> Output {
        self.command(prog, args).output().expect(prog)
    }

    fn ok(&self, prog: &str, args: &[&str]) -> String {
        let r = self.run(prog, args);
        assert!(r.status.success(), "{prog} {args:?}: {} {}", r.status, String::from_utf8_lossy(&r.stderr));
        String::from_utf8_lossy(&r.stdout).into_owned()
    }
}

fn bench(name: &str) -> Option<Bench> {
    let Some(payload) = std::env::var_os("UNAOS_MUSL_TOOLCHAIN").map(PathBuf::from) else {
        test_fetch::skipped("UNAOS_MUSL_TOOLCHAIN names no unpacked musl toolchain");
        return None;
    };
    if let Some(t) = ["clang", "ld.lld", "gcc"].iter().find(|t| !Command::new(t).arg("--version").output().is_ok_and(|o| o.status.success())) {
        test_fetch::skipped(&format!("{t} absent"));
        return None;
    }
    let b = Bench { root: Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("musl-{name}-{}", std::process::id())), payload };
    let std_lib = b.payload.join(format!("rust-std-nightly-{TRI}/rust-std-{TRI}/lib/rustlib/{TRI}/lib"));
    let sh = Command::new("sh").arg(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/dyn/build.sh")).arg(std_lib.join("self-contained")).arg(b.at("dyn")).output().expect("sh");
    assert!(sh.status.success(), "fixtures/dyn/build.sh: {}", String::from_utf8_lossy(&sh.stderr));
    let home = b.at(&format!("sys/lib/rustlib/{TRI}"));
    std::fs::create_dir_all(home.join("bin")).unwrap();
    std::fs::create_dir_all(b.at("job")).unwrap();
    std::os::unix::fs::symlink(&std_lib, home.join("lib")).unwrap();
    let rustc = format!("rustc-nightly-{TRI}/rustc");
    b.script("bin/rustc", &format!("{rustc}/bin/rustc"), &format!("--sysroot '{}' ", b.at("sys").display()));
    b.script("bin/cargo", &format!("cargo-nightly-{TRI}/cargo/bin/cargo"), "");
    b.script(&format!("sys/lib/rustlib/{TRI}/bin/rust-lld"), &format!("{rustc}/lib/rustlib/{TRI}/bin/rust-lld"), "");
    Some(b)
}

/// The musl rustc names no linker of its own (it asks for `cc`), so these say what arroyo's proof says: its own rust-lld, its own C start files.
const LINK: [&str; 4] = ["-Clinker=rust-lld", "-Clinker-flavor=gnu-lld", "-Zunstable-options", "-Clink-self-contained=yes"];

#[test]
fn the_musl_rustc_and_cargo_work_under_the_loader() {
    const PM: &str = include_str!("../fixtures/rustc/pm.rs");
    const USER: &str = include_str!("../fixtures/rustc/user.rs");
    const DERIVED: &str = "proc_macro: derived Hello for Probe\n";
    let Some(b) = bench("work") else { return };
    // The program built is static: the host starts it as it is.
    let said = |name: &str| String::from_utf8(Command::new(b.at(name)).output().unwrap_or_else(|e| panic!("{name}: {e}")).stdout).unwrap();
    for prog in ["rustc", "cargo"] {
        assert!(b.ok(prog, &["-vV"]).contains(&format!("host: {TRI}\n")), "{prog}");
    }
    b.put("job/hello.rs", include_str!("../fixtures/rustc/hello.rs"));
    b.ok("rustc", &[&["hello.rs", "-Zthreads=4"], &LINK[..]].concat());
    assert_eq!(said("job/hello"), "hello from rustc on ldso_core: sum=55\n");
    // A type error: rustc ends in a panic that unwinds through every object.
    b.put("job/bad.rs", "fn main() { let _x: u32 = \"no\"; }\n");
    let r = b.run("rustc", &["bad.rs"]);
    assert!(r.status.code() == Some(1) && String::from_utf8_lossy(&r.stderr).contains("E0308"), "{r:?}");
    // cargo: a proc-macro, dlopened, a build script and a program.
    let flags: Vec<String> = LINK.iter().map(|f| format!("{f:?}")).chain([format!("{:?}", format!("-L{}", b.at("dyn").display()))]).collect();
    b.put("job/.cargo/config.toml", &format!("[target.{TRI}]\nrustflags = [{}]\n", flags.join(", ")));
    b.put("job/Cargo.toml", "[workspace]\nmembers = [\"pm\", \"app\"]\nresolver = \"2\"\n");
    b.put("job/pm/Cargo.toml", "[package]\nname = \"pm\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[lib]\nproc-macro = true\n");
    b.put("job/pm/src/lib.rs", PM);
    b.put("job/app/Cargo.toml", "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\npm = { path = \"../pm\" }\n");
    b.put("job/app/build.rs", "fn main() { println!(\"cargo::rerun-if-changed=build.rs\"); }\n");
    b.put("job/app/src/main.rs", USER);
    b.ok("cargo", &["build", "--offline"]);
    assert_eq!(said("job/target/debug/app"), DERIVED);
}

/// The relinked libc.so has RELRO (lld gives it by itself), and musl's own start-up runs after the loader has closed those pages.
#[test]
fn musls_libc_runs_with_its_relro_closed() {
    let Some(b) = bench("relro") else { return };
    let mut p = b.command("rustc", &["-", "--crate-type=lib", "--emit=metadata", "-o", "out.rmeta"]).stdin(Stdio::piped()).spawn().unwrap();
    // It waits for its source; meanwhile, which pages of libc.so may be written?
    let libc = std::fs::read(b.at("dyn/libc.so")).unwrap();
    let word = |o: usize| u64::from_le_bytes(libc[o..o + 8].try_into().unwrap());
    let headers = u16::from_le_bytes([libc[56], libc[57]]) as usize;
    let relro = (0..headers).map(|i| word(32) as usize + i * 56).find(|o| libc[*o..*o + 4] == 0x6474_E552u32.to_le_bytes()).expect("PT_GNU_RELRO");
    let (lo, hi) = (word(relro + 16) & !4095, (word(relro + 16) + word(relro + 40)) & !4095);
    assert!(hi > lo);
    let mut last = String::new();
    let closed = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        last = std::fs::read_to_string(format!("/proc/{}/maps", p.id())).unwrap_or_default();
        let maps: Vec<(u64, u64, &str)> = last.lines().filter(|l| l.ends_with("/dyn/libc.so")).filter_map(|l| {
            let (r, rest) = l.split_once(' ')?;
            let (a, z) = r.split_once('-')?;
            Some((u64::from_str_radix(a, 16).ok()?, u64::from_str_radix(z, 16).ok()?, &rest[..4]))
        }).collect();
        let Some(base) = maps.first().map(|m| m.0) else { return false };
        maps.iter().any(|m| m.0 <= base + lo && m.1 >= base + hi && m.2 == "r--p")
    });
    p.stdin.take().unwrap().write_all(b"pub fn f() {}\n").unwrap();
    assert!(p.wait().unwrap().success());
    assert!(closed, "{lo:#x}..{hi:#x} of libc.so stayed open\n{last}");
}
