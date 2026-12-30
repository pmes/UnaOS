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
    assert_eq!(says(&d.join("mini"), &["hello"]), "exe_tls=3\npointer=1\n");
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
    let moved = write_as(d, "mini_far", &f);
    // This table is in no PT_LOAD, so the program must be given a copy to iterate.
    assert_eq!(says(&moved, &["hello"]), "exe_tls=3\npointer=1\n");
    assert_eq!(says(&moved, &["phdr"]), format!("exe_loads={}\n", loads(&table)));
}

// ---- RELRO (LDSORELRO, SR2138) ----

#[test]
fn relro_is_read_only_when_the_program_starts() {
    let d = built!();
    // `record`: the list the pages were taken by; `constructors`: what runs from the same pages.
    assert_eq!(says(&d.join("mini"), &["relro"]), "data=1\nrelro=0\nrecord=0\nconstructors=0\n");
    use std::os::unix::process::ExitStatusExt;
    let r = ldrun(&d.join("mini"), &["store"]);
    assert_eq!(String::from_utf8_lossy(&r.stdout), "ordinary store done\n");
    assert_eq!(r.status.signal(), Some(11), "a store into a RELRO page must fault");
}

/// The range ends where glibc ends it, at the last whole page: data that shares RELRO's last page is ordinary data.
#[test]
fn relro_keeps_to_whole_pages() {
    let d = built!();
    let mut f = std::fs::read(d.join("mini")).unwrap();
    let (at, table) = headers(&f);
    let k = table.chunks(56).position(|h| h[..4] == 0x6474_E552u32.to_le_bytes()).expect("PT_GNU_RELRO");
    let memsz = at + k * 56 + 40;
    let n = u64::from_le_bytes(f[memsz..memsz + 8].try_into().unwrap());
    assert!(n < 4096, "the probe's RELRO is one page: {n}"); // so 8 bytes less leave no whole page
    f[memsz..memsz + 8].copy_from_slice(&(n - 8).to_le_bytes());
    let short = write_as(d, "mini_short", &f);
    assert_eq!(says(&short, &["relro"]), "data=1\nrelro=1\nrecord=0\nconstructors=0\n");
}

/// `f` as a program beside `mini`.
fn write_as(d: &Path, name: &str, f: &[u8]) -> PathBuf {
    let p = d.join(name);
    std::fs::write(&p, f).unwrap();
    std::fs::set_permissions(&p, std::fs::metadata(d.join("mini")).unwrap().permissions()).unwrap();
    p
}

#[test]
fn relro_of_a_dlopened_object() {
    let d = built!();
    let rest = "record=0\nafter another dlopen\nrecord=0\nrelro of the first=0\nrelro of the program=0\n";
    // The constructor could not write there either. Full RELRO takes .got.plt with it, partial RELRO leaves it.
    let full = format!("ctor_could_write=0\ndata=1\nrelro=0\ngotplt=0\n{rest}");
    assert_eq!(says(&d.join("mini"), &["relro-dl", "plug.so"]), full);
    assert_eq!(says(&d.join("mini"), &["relro-dl", "plug_lazy.so"]), full.replace("gotplt=0", "gotplt=1"));
}

// ---- indirect functions (LDSOIFUNC, SR2141) ----

#[test]
fn indirect_functions_are_resolved_in_the_program() {
    let d = built!();
    // Three slots: the call and the pointer in the executable, the object's own.
    assert_eq!(says(&d.join("mini"), &["ifunc"]), "asked=3\ncall=1\npointer=1\nits own=1\ndlsym=1\n");
}

/// SR2142.
#[test]
fn an_object_reaches_its_own_symbol_in_an_old_version() {
    let d = built!();
    assert_eq!(says(&d.join("mini"), &["versions"]), "from outside=2\nfrom inside=1\n");
}

/// SR2143.
#[test]
fn packed_relative_relocations() {
    let d = built!();
    assert_eq!(says(&d.join("mini"), &["relr"]), "right=200\n");
}

/// SR2144: glibc's libc.so.6 cannot start without its own ld.so. Said by name, where the program would fault.
#[test]
fn a_libc_that_needs_its_own_loader_is_refused() {
    let dir = "/lib/x86_64-linux-gnu";
    if !Path::new(dir).join("ld-linux-x86-64.so.2").exists() || !Path::new("/bin/true").exists() {
        test_fetch::skipped("no glibc at /lib/x86_64-linux-gnu");
        return;
    }
    let r = Command::new(env!("CARGO_BIN_EXE_ldrun")).args(["-L", dir, "/bin/true"]).output().expect("ldrun");
    let err = String::from_utf8_lossy(&r.stderr);
    assert!(r.status.code() == Some(127) && err.contains("needs its own ld.so"), "{:?} {err}", r.status);
}

// ---- TLS of a dlopened object (LDSOTLS, SR2139) ----

#[test]
fn every_thread_sees_the_tls_of_a_dlopened_object() {
    let d = built!();
    let want = "older thread=5\nits own write=9\nyounger thread=5\nits own write=9\ncaller=5\npointer=1\nrest of the block=1\n";
    for so in ["plug.so", "plug_big.so", "plug_odd.so"] {
        assert_eq!(says(&d.join("mini"), &["tls", so]), want, "{so}");
    }
}

#[test]
fn initial_exec_tls_is_in_every_thread_or_refused() {
    let d = built!();
    assert_eq!(says(&d.join("mini"), &["tls-alone", "plug_ie.so"]), "caller=5\nyounger thread=5\nits own write=9\n");
    refused(d, "plug_ie.so", "initial-exec with an initial image");
}

#[test]
fn tls_that_does_not_fit_is_refused() {
    let d = built!();
    refused(d, "plug_huge.so", "static TLS surplus exhausted");
    refused(d, "plug_wide.so", "TLS alignment 128 refused");
}

/// With a thread running, `dlopen` of `so` fails and says `why`; asked again it fails again, not finding the object "loaded".
fn refused(d: &Path, so: &str, why: &str) {
    let r = ldrun(&d.join("mini"), &["tls", so]);
    let out = String::from_utf8_lossy(&r.stdout);
    assert_eq!(r.status.code(), Some(1), "{so}: {out}");
    assert!(out.contains(why) && out.ends_with("again=0\n"), "{so}: {out}");
}

#[test]
fn a_signal_in_the_middle_of_the_first_use_loses_nothing() {
    let d = built!();
    let out = says(&d.join("mini"), &["tls-signal", "plug_big.so"]);
    eprintln!("{out}");
    assert!(out.starts_with("threads that lost a write=0\n"), "{out}");
    if out.contains("ran in=0\n") {
        test_fetch::skipped("no signal reached a thread in its first use");
    }
}

/// An address space that is only written down: files are read, nothing runs. It knows its threads.
#[derive(Default)]
struct Paper {
    pages: std::collections::BTreeMap<u64, Vec<u8>>,
    next: u64,
    threads: Option<Vec<u64>>,
}

impl Paper {
    fn each(&mut self, va: u64, n: usize, mut f: impl FnMut(&mut u8, usize)) -> bool {
        (0..n).all(|i| {
            let a = va + i as u64;
            self.pages.get_mut(&(a >> 12)).map(|p| f(&mut p[a as usize & 4095], i)).is_some()
        })
    }
}

impl ldso_core::Space for Paper {
    type File = PathBuf;
    fn open(&mut self, path: &[u8]) -> Result<Option<(PathBuf, u64)>, String> {
        let p = PathBuf::from(std::str::from_utf8(path).map_err(|e| e.to_string())?);
        Ok(std::fs::metadata(&p).ok().map(|m| (p, m.len())))
    }
    fn read_file(&mut self, f: &PathBuf, off: u64, buf: &mut [u8]) -> bool {
        let all = std::fs::read(f).unwrap();
        let off = off as usize;
        all.get(off..off + buf.len()).map(|b| buf.copy_from_slice(b)).is_some()
    }
    fn reserve(&mut self, len: u64, _: Option<u64>) -> Result<u64, String> {
        self.next += len + 4096;
        Ok(0x10_0000_0000 + self.next - len)
    }
    fn map_file(&mut self, va: u64, len: u64, f: &PathBuf, off: u64, prot: u32) -> bool {
        let mut b = std::fs::read(f).unwrap().split_off(off as usize);
        b.resize(len as usize, 0);
        self.map_anon(va, len, prot) && self.write(va, &b)
    }
    fn map_anon(&mut self, va: u64, len: u64, _: u32) -> bool {
        (va >> 12..(va + len) >> 12).for_each(|p| drop(self.pages.insert(p, vec![0; 4096])));
        true
    }
    fn map_code(&mut self, va: u64, bytes: &[u8]) -> bool {
        self.map_anon(va, 4096, 5) && self.write(va, bytes)
    }
    fn write(&mut self, va: u64, data: &[u8]) -> bool {
        self.each(va, data.len(), |b, i| *b = data[i])
    }
    fn read(&mut self, va: u64, out: &mut [u8]) -> bool {
        self.each(va, out.len(), |b, i| out[i] = *b)
    }
    fn thread_pointers(&mut self) -> Option<Vec<u64>> {
        self.threads.clone()
    }
}

/// A host that names its threads (the kernel can) has the initial-exec image put into each, the caller's block too if it was left out.
#[test]
fn a_host_that_names_its_threads_gets_the_image_in_each() {
    use ldso_core::Space;
    let d = built!();
    let path = |n: &str| d.join(n).to_str().unwrap().as_bytes().to_vec();
    let (mut sp, mut l) = (Paper::default(), ldso_core::Loader::new(Vec::new()));
    l.load_program(&mut sp, &path("mini"), None).unwrap();
    let mut thread = || {
        let at = sp.reserve(32768, None).unwrap();
        sp.map_anon(at, 32768, 3);
        at + 32000
    };
    let (caller, older) = (thread(), thread());
    assert_eq!(l.dlopen(&mut sp, Some(&path("plug_ie.so")), 2, caller), 0, "no answer: refused");
    sp.threads = Some(vec![older]);
    assert_ne!(l.dlopen(&mut sp, Some(&path("plug_ie.so")), 2, caller), 0);
    let o = l.objs.last().unwrap();
    let mut image = vec![0u8; o.tls.unwrap().filesz as usize];
    assert!(sp.read(o.base + o.tls.unwrap().vaddr, &mut image) && image.iter().any(|&b| b != 0));
    for tp in [caller, older] {
        let mut block = vec![0u8; image.len()];
        assert!(sp.read(tp - o.tls_dist, &mut block));
        assert_eq!(block, image);
    }
}
