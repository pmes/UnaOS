// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// LDSOGNU (SR2145): the host's REAL rustc and cargo under `ldrun`. They are programs over glibc, whose libc.so.6 this loader cannot start, so
// fixtures/gnu relinks the host's static one. It needs gcc, ld.lld, llvm-objcopy, ar, python3, glibc's libc.a, libgcc_s.so.1, libz.so.1, and a
// toolchain of glibc programs; without one of them it is NOT RUN, and says which. Nothing is fetched (cargo is given --offline and has
// nothing to ask for); all it writes is in a directory of its own, removed at the end.
#[path = "../../../test_fetch.rs"]
mod test_fetch;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The libraries, and the directory the jobs run in; gone when the test ends, failed or not.
struct Bench {
    root: PathBuf,
    bin: PathBuf,
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Bench {
    fn job(&self, name: &str) -> PathBuf {
        self.root.join("job").join(name)
    }

    /// `prog` of the toolchain under the loader.
    fn run(&self, prog: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ldrun"))
            .arg("-L")
            .arg(&self.root)
            .arg(self.bin.join(prog))
            .args(args)
            .current_dir(self.job(""))
            .env("TMPDIR", self.job(""))
            .env("CARGO_NET_OFFLINE", "true")
            .env("CARGO_TARGET_DIR", self.job("target"))
            .env("RUSTC", self.job("rustc")) // cargo's rustc: under the loader too
            .env_remove("RUSTC_WRAPPER")
            .env_remove("RUSTC_WORKSPACE_WRAPPER")
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .output()
            .expect("ldrun")
    }

    fn ok(&self, prog: &str, args: &[&str]) -> String {
        let r = self.run(prog, args);
        assert!(r.status.success(), "{prog} {args:?}: {} {}", r.status, String::from_utf8_lossy(&r.stderr));
        String::from_utf8_lossy(&r.stdout).into_owned()
    }

    fn put(&self, name: &str, text: &str) {
        std::fs::create_dir_all(self.job(name).parent().unwrap()).unwrap();
        std::fs::write(self.job(name), text).unwrap();
    }
}

fn bench() -> Option<Bench> {
    let sysroot = Command::new("rustc").args(["--print", "sysroot"]).output().expect("rustc").stdout;
    let b = Bench {
        root: Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("gnu-{}", std::process::id())),
        bin: Path::new(String::from_utf8(sysroot).unwrap().trim()).join("bin"),
    };
    if !["rustc", "cargo"].iter().all(|p| std::fs::read(b.bin.join(p)).is_ok_and(|b| b.windows(9).any(|w| w == b"libc.so.6"))) {
        test_fetch::skipped("the toolchain's rustc and cargo are not glibc programs");
        return None;
    }
    let r = Command::new("sh").arg(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/gnu/build.sh")).arg(&b.root).output().expect("sh");
    if r.status.code() == Some(3) {
        test_fetch::skipped(&String::from_utf8_lossy(&r.stdout));
        return None;
    }
    assert!(r.status.success(), "fixtures/gnu/build.sh: {}", String::from_utf8_lossy(&r.stderr));
    let quoted = |p: &Path| format!("'{}'", p.display());
    let under = [Path::new(env!("CARGO_BIN_EXE_ldrun")), &b.root, &b.bin.join("rustc")].map(quoted);
    b.put("rustc", &format!("#!/bin/sh\nexec {} -L {} {} \"$@\"\n", under[0], under[1], under[2]));
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(b.job("rustc"), std::fs::Permissions::from_mode(0o755)).unwrap();
    Some(b)
}

/// The program at `path`, by the host's own loader.
fn plain(path: PathBuf) -> String {
    String::from_utf8(Command::new(path).output().expect("the program built").stdout).unwrap()
}

#[test]
fn the_real_rustc_and_cargo_work_under_the_loader() {
    const HELLO: &str = include_str!("../fixtures/rustc/hello.rs");
    const PM: &str = include_str!("../fixtures/rustc/pm.rs");
    const USER: &str = include_str!("../fixtures/rustc/user.rs");
    const DERIVED: &str = "proc_macro: derived Hello for Probe\n";
    let Some(b) = bench() else { return };
    // The same words as when the host's loader starts them.
    for prog in ["rustc", "cargo"] {
        let host = Command::new(b.bin.join(prog)).arg("-vV").output().unwrap().stdout;
        assert_eq!(b.ok(prog, &["-vV"]), String::from_utf8(host).unwrap());
    }
    // A program, and a type error: rustc ends in a panic that unwinds through every object, and exits 1.
    b.put("hello.rs", HELLO);
    b.ok("rustc", &["hello.rs", "-o", "hello"]);
    assert_eq!(plain(b.job("hello")), "hello from rustc on ldso_core: sum=55\n");
    b.put("bad.rs", "fn main() { let _x: u32 = \"no\"; }\n");
    let r = b.run("rustc", &["bad.rs"]);
    assert!(r.status.code() == Some(1) && String::from_utf8_lossy(&r.stderr).contains("E0308"), "{r:?}");
    // A proc-macro, dlopened.
    b.put("pm.rs", PM);
    b.put("user.rs", USER);
    b.ok("rustc", &["--crate-type", "proc-macro", "pm.rs"]);
    b.ok("rustc", &["user.rs", "--extern", "pm=libpm.so", "-o", "user"]);
    assert_eq!(plain(b.job("user")), DERIVED);
    // cargo, offline, over a workspace of the two.
    b.put("Cargo.toml", "[workspace]\nmembers = [\"pm\", \"app\"]\nresolver = \"2\"\n");
    b.put("pm/Cargo.toml", "[package]\nname = \"pm\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[lib]\nproc-macro = true\n");
    b.put("pm/src/lib.rs", PM);
    b.put("app/Cargo.toml", "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\npm = { path = \"../pm\" }\n");
    b.put("app/src/main.rs", USER);
    b.ok("cargo", &["build", "--offline"]);
    assert_eq!(plain(b.job("target/debug/app")), DERIVED);
}
