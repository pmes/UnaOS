// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// LDSOMINI (SR2137): the loader's duties one at a time, over fixtures/mini (a freestanding libc of one page), under `ldrun`. It needs
// clang and ld.lld only, so it judges on a host with no musl target, where `dyn_probe` (tests/host.rs) cannot.
#[path = "../../../test_fetch.rs"]
mod test_fetch;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

/// The directory fixtures/mini is built in, once per run; `None` (after the NOT RUN line) without the tools.
macro_rules! built {
    () => {
        match mini_dir() {
            Some(d) => d,
            None => {
                test_fetch::skipped("clang/ld.lld absent");
                return;
            }
        }
    };
}

fn mini_dir() -> Option<&'static Path> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let have = |t: &str| Command::new(t).arg("--version").output().is_ok_and(|o| o.status.success());
        if !have("clang") || !have("ld.lld") {
            return None;
        }
        let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("mini");
        let sh = Command::new("sh").arg(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/mini/build.sh")).arg(&out).status().expect("sh");
        assert!(sh.success(), "fixtures/mini/build.sh failed");
        Some(out)
    })
    .as_deref()
}

fn ldrun(prog: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ldrun")).arg(prog).args(args).output().expect("ldrun")
}

/// What the program printed; it must have exited 0.
fn says(prog: &Path, args: &[&str]) -> String {
    let r = ldrun(prog, args);
    let out = String::from_utf8_lossy(&r.stdout).into_owned();
    assert_eq!(r.status.code(), Some(0), "{args:?}: {out}{}", String::from_utf8_lossy(&r.stderr));
    out
}

#[test]
fn starts_a_program() {
    let d = built!();
    assert_eq!(says(&d.join("mini"), &["hello"]), "exe_tls=3\n");
    assert_eq!(says(&d.join("mini"), &["phdr"]), format!("exe_loads={}\n", loads(&headers(&std::fs::read(d.join("mini")).unwrap()).1)));
}

/// The program-header table: where it is in the file, and its bytes.
fn headers(f: &[u8]) -> (usize, Vec<u8>) {
    let at = u64::from_le_bytes(f[32..40].try_into().unwrap()) as usize;
    let len = u16::from_le_bytes(f[56..58].try_into().unwrap()) as usize * 56;
    (at, f[at..at + len].to_vec())
}

fn loads(table: &[u8]) -> usize {
    table.chunks(56).filter(|h| h[..4] == [1, 0, 0, 0]).count()
}

/// BOLT leaves the program-header table wherever it wrote its new segment: 92 MB into the driver of rustc 1.101 nightly.
#[test]
fn header_table_far_into_the_file() {
    let d = built!();
    let mut f = std::fs::read(d.join("mini")).unwrap();
    let (at, mut table) = headers(&f);
    f[at..at + table.len()].fill(0xAA); // nothing may read the old place, so PT_PHDR, which names it, becomes PT_NULL
    for h in table.chunks_mut(56).filter(|h| h[..4] == [6, 0, 0, 0]) {
        h[0] = 0;
    }
    let far = 200_000usize;
    f.resize(far, 0);
    f.extend_from_slice(&table);
    f[32..40].copy_from_slice(&(far as u64).to_le_bytes());
    let moved = d.join("mini_far");
    std::fs::write(&moved, &f).unwrap();
    std::fs::set_permissions(&moved, std::fs::metadata(d.join("mini")).unwrap().permissions()).unwrap();
    // This table is in no PT_LOAD, so the program must be given a copy to iterate.
    assert_eq!(says(&moved, &["hello"]), "exe_tls=3\n");
    assert_eq!(says(&moved, &["phdr"]), format!("exe_loads={}\n", loads(&table)));
}
