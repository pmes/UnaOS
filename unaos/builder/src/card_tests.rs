// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFSTAGE (LEDGER SR2227): the card's steps on small trees; and one card by the tools as arroyo calls them beside one by the
// builder, when UNAOS_CARD_TOOLS names a folder with unafs, mica and una-card. No device is written to.
use super::*;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::process::Command;
use unafs::{BlockDevice, FileKind};
use unafs_stage::jobs_core;

const DAY: u64 = 1_790_000_000;

fn put(f: PathBuf, data: impl AsRef<[u8]>) {
    fs::create_dir_all(f.parent().unwrap()).unwrap();
    fs::write(f, data).unwrap();
}
fn repo() -> PathBuf {
    fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap()
}

/// A source with a few jobs and pins, and the two staged trees.
struct Small {
    dir: PathBuf,
    knobs: BTreeMap<&'static str, String>,
    said: RefCell<Vec<String>>,
    bootlist: bool,
}

impl Small {
    fn new(tag: &str) -> Small {
        let d = std::env::temp_dir().join(format!("card-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let (root, t) = (d.join("root"), d.join("target"));
        let jobs = fs::read_to_string(repo().join(jobs_core::STATUS_TSV)).unwrap();
        put(root.join(jobs_core::STATUS_TSV), jobs.lines().take(4).map(|l| format!("{l}\n")).collect::<String>());
        for (_, f) in jobs_core::LEDGERS.iter().chain(jobs_core::QUEUES.iter()) {
            put(root.join(f), "# none\n");
        }
        put(root.join("unaos/fixtures/TESTS.LIST"), "fs\n");
        for (f, data) in [("kernel.elf", "kernel"), ("EFI/BOOT/BOOTX64.EFI", "loader"), ("APPS/STAT.ELF", "stat"), ("LIB/rustc/a.so", "library"), ("system/fonts/A.ttf", "font")] {
            put(t.join("x86_64_esp").join(f), data);
        }
        for (f, data) in [("hello.txt", "DATA volume\n"), ("APPS/VUG.ELF", "vug"), ("system/trust/roots.pem", "roots")] {
            put(t.join("x86_64_data").join(f), data);
        }
        fs::create_dir_all(t.join("x86_64_esp/system/empty")).unwrap();
        unafs::clock::set_clock_hook(now);
        NOW.store(DAY, Ordering::Relaxed);
        Small { dir: d, knobs: BTreeMap::new(), said: RefCell::default(), bootlist: false }
    }
    fn at(&self, p: &str) -> PathBuf {
        self.dir.join(p)
    }
    fn card(&self) -> PathBuf {
        self.at("target/card.img")
    }
    fn lay_to(&self, target: &Path, out: &Path) -> Res<()> {
        self.said.borrow_mut().clear();
        lay(&Ask { root: &self.at("root"), target, out, bootlist: self.bootlist, date: Some(DAY), knob: &|k| self.knobs.get(k).cloned(), room: (16, 1), say: &|l| self.said.borrow_mut().push(l.into()) })
    }
    fn lay(&self) -> Res<()> {
        self.lay_to(&self.at("target"), &self.card())
    }
    fn heard(&self, what: &str) {
        assert!(self.said.borrow().iter().any(|l| l.contains(what)), "{what}: {:#?}", self.said.borrow());
    }
    /// Refused, and what a refusal must not leave is not there.
    fn refused(&self, why: &str) {
        fs::write(self.card(), "an older card").unwrap();
        let e = self.lay().expect_err(why);
        assert!(e.contains(why), "{why}: {e}");
        self.nothing_left();
    }
    fn nothing_left(&self) {
        let left: Vec<_> = fs::read_dir(self.at("target")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| n.ends_with(".img")).collect();
        assert!(left.is_empty(), "{left:?}");
    }
}

impl Drop for Small {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// p2 of a card file, as a file of its own.
fn p2(card: &Path, to: &Path) -> PathBuf {
    let b = fs::read(card).unwrap();
    let t = amber_core::gpt::parse_image(&b).unwrap();
    let p = &t.entries[1].1;
    fs::write(to, &b[p.first_lba as usize * 512..(p.last_lba as usize + 1) * 512]).unwrap();
    to.into()
}

/// Every path of a volume: a folder or a file's bytes, and its attributes.
type Tree = BTreeMap<String, (Option<Vec<u8>>, BTreeMap<String, String>)>;
fn tree<D: BlockDevice>(fs: &mut UnaFS<D>) -> Tree {
    let (mut all, mut next) = (Tree::new(), vec![String::new()]);
    while let Some(d) = next.pop() {
        let id = fs.resolve_path(if d.is_empty() { "/" } else { &d }).unwrap();
        for e in fs.ls(id).unwrap() {
            let p = format!("{d}/{}", e.name);
            let ino = fs.read_inode(e.inode_id).unwrap();
            let keys: Vec<String> = ino.attributes.keys().chain(ino.large_attributes.keys()).cloned().collect();
            let attrs = keys.into_iter().map(|k| (k.clone(), format!("{:?}", fs.get_attribute(e.inode_id, &k).unwrap()))).collect();
            let data = (e.kind == FileKind::File).then(|| fs.read_data(e.inode_id, 0, ino.size).unwrap());
            if data.is_none() {
                next.push(p.clone());
            }
            all.insert(p, (data, attrs));
        }
    }
    all
}

#[test]
fn a_card_has_what_was_staged_and_twice_the_same_bytes() {
    let mut s = Small::new("whole");
    s.bootlist = true;
    s.knobs.insert("UNAOS_AUTOLOCK_FIXTURE", "1".into());
    s.lay().unwrap();
    let first = fs::read(s.card()).unwrap();
    assert!(!s.at("target/unafs-x86.img").exists(), "the volume was left behind");
    s.lay().unwrap();
    assert!(fs::read(s.card()).unwrap() == first, "the same trees, date and clock, and another card");
    for l in ["TRUST: not needed", "UnaFS volume 16 MiB", "ROOTACL: /lib owner=system", "BOOTLIST (B817/B874): staged TESTS.LIST", "AUTOLOCK3"] {
        s.heard(l);
    }
    s.heard(&format!("sha256: {}", sha256_of(&s.card()).unwrap()));

    let v = p2(&s.card(), &s.at("p2"));
    let mut fs = mount(&v).unwrap();
    let t = tree(&mut fs);
    let file = |p: &str| String::from_utf8(t[p].0.clone().unwrap()).unwrap();
    for (p, data) in [("/apps/STAT.ELF", "stat"), ("/apps/VUG.ELF", "vug"), ("/lib/rustc/a.so", "library"), ("/system/fonts/A.ttf", "font"), ("/system/trust/roots.pem", "roots"), ("/system/fixtures/autolock.cred", "una\ncorrect-horse\n")] {
        assert_eq!(file(p), data, "{p}");
    }
    assert!(t["/system/empty"].0.is_none());
    for d in ["/apps", "/lib", "/system"] {
        assert!(t[d].1["owner"].contains("system"), "{d}: {:?}", t[d].1);
    }
    assert!(t[type_registry_dir()].1.values().any(|v| v.contains("h=")), "no stamp on the registry");
    assert!(t.keys().any(|k| k.starts_with("/jobs/status/ST")), "no jobs");
    // On p1: the boot files and the list, and nothing that lives on p2.
    let card = fs::read(s.card()).unwrap();
    let e = amber_core::gpt::parse_image(&card).unwrap().entries[0].1.clone();
    let mut esp = amber_core::block::MemBlock::from_bytes(card[e.first_lba as usize * 512..(e.last_lba as usize + 1) * 512].to_vec());
    amber_core::fat32_check::check(&mut esp).unwrap();
    let on = fatfs::FileSystem::new(std::io::Cursor::new(esp.data), fatfs::FsOptions::new()).unwrap();
    let mut names: Vec<String> = on.root_dir().iter().map(|f| f.unwrap().file_name()).collect();
    names.sort();
    assert_eq!(names, ["EFI", "TESTS.LIST", "hello.txt", "kernel.elf"]);
}

fn type_registry_dir() -> &'static str {
    "/system/filetypes"
}

#[test]
fn a_source_without_evidence_says_so_and_has_the_same_jobs() {
    let s = Small::new("papers");
    s.lay().unwrap();
    s.heard(NO_PAPERS);
    s.heard("were not checked");
    s.heard("export=identical verify=0/0");
    let without = tree(&mut mount(&p2(&s.card(), &s.at("a"))).unwrap());
    assert!(!without.contains_key("/jobs/owed"));
    // The same source with a flight in it.
    put(s.at("root/docs/dev/evidence/round/FLIGHT7.md"), "# f7\n\n## 3. The order\n\nALPHA first, BETA then.\n");
    s.lay().unwrap();
    assert!(!s.said.borrow().iter().any(|l| l.contains(NO_PAPERS)));
    let mut with = tree(&mut mount(&p2(&s.card(), &s.at("b"))).unwrap());
    let owed = with.remove("/jobs/owed").expect("no /jobs/owed");
    assert!(owed.1.values().any(|v| v.contains("f7")), "{owed:?}");
    assert!(with == without, "the records differ");
}

#[test]
fn a_refusal_leaves_no_card_and_no_volume() {
    let mut s = Small::new("refused");
    // The trust bundle: asked for by either knob, absent, without a pin, another than the pin, the pin's.
    let pem = s.at("target/x86_64_data/system/trust/roots.pem");
    s.knobs.insert("UNAOS_LUMEN", "1".into());
    s.refused("!= pin none");
    put(s.at("root/system/trust/roots.pem.sha256"), format!("{}  roots.pem\n", "0".repeat(64)));
    s.refused(&format!("!= pin {}", "0".repeat(64)));
    let good = sha256_of(&pem).unwrap();
    put(s.at("root/system/trust/roots.pem.sha256"), format!("{good}  roots.pem\n"));
    fs::remove_file(&pem).unwrap();
    s.refused("roots.pem absent");
    s.knobs.remove("UNAOS_LUMEN");
    s.knobs.insert("UNAOS_NETRING3", "1".into());
    s.refused("roots.pem absent");
    put(pem, "roots");
    s.lay().unwrap();
    s.heard(&format!("TRUST: card carries /system/trust/roots.pem (5 B, pin {})", &good[..8]));

    // Firmware: each set's knob, its path not absolute, and each file missing in turn.
    for f in &FIRMWARE {
        s.knobs.insert(f.knob, "bunker".into());
        s.refused("must be absolute: bunker");
        let from = s.at(f.tag);
        fs::create_dir_all(&from).unwrap();
        s.knobs.insert(f.knob, from.to_str().unwrap().into());
        for (i, (name, _)) in f.files.iter().enumerate() {
            s.refused(&format!("{name} missing or unreadable"));
            put(from.join(name), format!("{} {i}", f.tag));
        }
        s.knobs.remove(f.knob);
    }

    // A file where a folder must be; no kernel; the jobs' text gone.
    let apps = s.at("target/x86_64_data/APPS");
    fs::rename(&apps, s.at("away")).unwrap();
    put(apps.join("STAT.ELF/x"), "");
    s.refused("STAT.ELF");
    fs::remove_dir_all(&apps).unwrap();
    fs::rename(s.at("away"), &apps).unwrap();
    let status = s.at("root").join(jobs_core::STATUS_TSV);
    fs::rename(&status, s.at("status")).unwrap();
    s.refused("UNAOSVOLUME: read docs/dev/STATUS.tsv: ");
    fs::rename(s.at("status"), &status).unwrap();
    // The last step: a name FAT cannot hold.
    put(s.at("target/x86_64_esp/a:b"), "");
    s.refused("a:b");
    fs::remove_file(s.at("target/x86_64_esp/a:b")).unwrap();
    s.lay().unwrap();
    fs::remove_file(s.at("target/x86_64_esp/kernel.elf")).unwrap();
    s.refused("no kernel.elf there");
}

/// The digests against the pins, as arroyo's fw_stage_pinned says them; the kernel is what refuses.
#[test]
fn firmware_is_staged_with_its_digests_beside_the_pins() {
    let mut s = Small::new("firmware");
    let sum = |t: &str| crypto_core::sha2::sha256(t.as_bytes()).iter().map(|b| format!("{b:02X}")).collect::<String>();
    for (f, pins) in FIRMWARE.iter().zip(["MATCH", "UNPINNED", "MISMATCH"]) {
        let mut rows = "# a comment\n\n".to_string();
        for (i, (name, role)) in f.files.iter().enumerate() {
            put(s.at(f.tag).join(name), format!("{} {i}", f.tag));
            match (pins, i) {
                ("UNPINNED", 1) => {}
                ("MISMATCH", 1) => rows += &format!("{role} {}\n", "0".repeat(64)),
                _ => rows += &format!("{role} {}\n", sum(&format!("{} {i}", f.tag))),
            }
        }
        put(s.at("root/unaos/firmware").join(f.pins), rows);
        let from = s.at(f.tag).to_str().unwrap().to_string();
        s.knobs.insert(f.knob, from);
    }
    s.lay().unwrap();
    s.heard("WIFI-FW: firmware/b43.pins vs the staged set -> MATCH");
    s.heard("MT7925-FW: firmware/mt7925.pins vs the staged set -> UNPINNED");
    s.heard("KEPLER-FW: firmware/kepler.pins vs the staged set -> MISMATCH");
    s.heard(&format!("WIFI-FW: ucode29_mimo.fw sha256={} bytes=9 pin-row: ucode", sum("WIFI-FW 0").to_lowercase()));
    for f in &FIRMWARE {
        for (i, (name, _)) in f.files.iter().enumerate() {
            assert_eq!(fs::read_to_string(s.at("target/x86_64_esp").join(f.esp).join(name)).unwrap(), format!("{} {i}", f.tag));
        }
    }
    let t = tree(&mut mount(&p2(&s.card(), &s.at("p2"))).unwrap());
    assert_eq!(t["/FIRMWARE/ht0initvals29.fw"].0.as_deref(), Some(&b"WIFI-FW 1"[..]));
    assert!(!t.keys().any(|k| k.contains("fuc") || k.contains("MT7925")), "only the wifi set is on p2");
    // The tree's own pin files hold a row for every role that is asked for, or none at all.
    for f in &FIRMWARE {
        let text = fs::read_to_string(repo().join("unaos/firmware").join(f.pins)).unwrap();
        let roles: Vec<&str> = text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_whitespace().next()).collect();
        assert!(roles.is_empty() || f.files.iter().all(|(_, r)| roles.contains(r)), "{}: {roles:?}", f.pins);
    }
}

#[test]
fn the_volume_is_as_large_as_arroyo_made_it() {
    for (content, asked, room, want) in [(0, None, ROOM, 4096), (2867, None, ROOM, 4096), (2868, None, ROOM, 4097), (4000, None, ROOM, 5512), (0, Some("5000"), ROOM, 5000), (4000, Some("5000"), ROOM, 5512), (0, Some("4095"), ROOM, 4096), (0, Some("much"), ROOM, 4096), (0, Some(""), ROOM, 4096)] {
        assert_eq!(volume_mib(content, asked, room), want, "{content} {asked:?}");
    }
    let s = Small::new("size");
    put(s.at("d/a"), [0; 4097]);
    put(s.at("d/b/c"), [0; 1]);
    put(s.at("d/b/none"), []);
    assert_eq!(takes_kib(&s.at("d")).unwrap(), 4 + 8 + 4 + 4);
}

/// A device is not removed and not resized, and is told what it holds. /dev/null stands for one, behind a link.
#[test]
#[cfg(unix)]
fn a_device_that_cannot_hold_it_is_refused_and_stays() {
    let s = Small::new("device");
    let link = s.at("target/device");
    std::os::unix::fs::symlink("/dev/null", &link).unwrap();
    let e = s.lay_to(&s.at("target"), &link).unwrap_err();
    assert!(e.contains("0 sectors, and the card needs") && e.contains("holds no whole card"), "{e}");
    assert!(link.is_symlink() && una_card::twins::is_device(&link));
    s.nothing_left();
}

/// A disk that is full: while the volume is filled, and while the card is written. A small tmpfs stands for it.
#[test]
#[cfg(target_os = "linux")]
fn a_full_disk_leaves_nothing() {
    struct Mounted(PathBuf);
    impl Drop for Mounted {
        fn drop(&mut self) {
            let _ = Command::new("umount").arg(&self.0).status();
        }
    }
    let s = Small::new("full");
    let m = s.at("small");
    fs::create_dir_all(&m).unwrap();
    if !Command::new("mount").args(["-t", "tmpfs", "-o", "size=4m", "tmpfs"]).arg(&m).output().is_ok_and(|o| o.status.success()) {
        return crate::test_fetch::skipped("no right to mount a small tmpfs");
    }
    let small = Mounted(m.clone());
    let big: Vec<u8> = (0..5u32 << 18).flat_map(|i| i.wrapping_mul(2_654_435_761).to_le_bytes()).collect();
    put(s.at("target/x86_64_esp/LIB/big"), &big);
    // The card on the full disk, the volume elsewhere.
    let e = s.lay_to(&s.at("target"), &m.join("card.img")).unwrap_err();
    assert!(e.contains("No space left"), "{e}");
    assert_eq!(fs::read_dir(&m).unwrap().count(), 0, "half a card was left");
    s.nothing_left();
    // The volume on it: the trees are links, for they need room too.
    for t in ["x86_64_esp", "x86_64_data"] {
        std::os::unix::fs::symlink(s.at("target").join(t), m.join(t)).unwrap();
    }
    let e = s.lay_to(&m, &s.card()).unwrap_err();
    assert!(e.contains("No space left") && e.contains("ROOTDISK2"), "{e}");
    assert_eq!(fs::read_dir(&m).unwrap().count(), 2, "the volume was left");
    s.nothing_left();
    drop(small);
}

/// One staged tree and this repository's jobs: the card by the tools, called as arroyo calls them, and by the builder.
#[test]
fn the_builders_card_is_the_tools_card() {
    let Some(tools) = std::env::var_os("UNAOS_CARD_TOOLS").map(PathBuf::from) else { return crate::test_fetch::skipped("UNAOS_CARD_TOOLS names no folder with unafs, mica and una-card") };
    let s = Small::new("tools");
    let (root, target) = (repo(), s.at("target"));
    put(target.join("x86_64_esp/LIB/rustc/big"), (0..3_000_000u32).flat_map(|i| i.to_le_bytes()).collect::<Vec<_>>());
    let run = |tool: &str, args: &[&str]| {
        let o = Command::new(tools.join(tool)).args(args).output().unwrap();
        assert!(o.status.success(), "{tool} {args:?}: {}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        String::from_utf8(o.stdout).unwrap()
    };
    let p = |x: PathBuf| x.to_str().unwrap().to_string();
    let (vol, theirs) = (p(s.at("v.img")), p(s.at("theirs.img")));
    let (esp, data) = (p(target.join("x86_64_esp")), p(target.join("x86_64_data")));
    let mib = "141"; // 11 MiB of content, a quarter of it, and 128 here, in whole numbers
    run("unafs", &["init", "-p", &vol, "-s", mib]);
    for (from, to) in [("x86_64_esp/APPS", "/apps"), ("x86_64_data/APPS", "/apps"), ("x86_64_esp/LIB", "/lib"), ("x86_64_esp/system", "/system"), ("x86_64_data/system", "/system")] {
        run("unafs", &["put", &p(target.join(from)), to, "-i", &vol]);
    }
    run("unafs", &["filetypes", "-i", &vol]);
    for t in ["/apps", "/lib", "/system"] {
        run("unafs", &["ls", "-p", t, "-i", &vol]);
        run("unafs", &["attr-set", t, "owner", "\"system\"", "-i", &vol]);
    }
    let said = run("mica", &["jobs", "build", "--repo", &p(root.clone()), "--img", &vol, "--into"]);
    let date = DAY.to_string();
    let card = run("una-card", &["--esp", &esp, "--data", &data, "--skip", "APPS", "--skip", "LIB", "--skip", "system", "--unafs", &vol, "-o", &theirs, "--date", &date]);

    lay(&Ask { root: &root, target: &target, out: &s.card(), bootlist: false, date: Some(DAY), knob: &|_| None, room: (128, 1), say: &|l| s.said.borrow_mut().push(l.into()) }).unwrap();
    s.heard(&format!("UnaFS volume {mib} MiB"));
    // The lines a log reader keys on.
    for l in said.lines().filter(|l| l.contains(":: UNAOSVOLUME:")).chain(card.lines()) {
        s.heard(l);
    }
    let (a, b) = (fs::read(&theirs).unwrap(), fs::read(s.card()).unwrap());
    let t = amber_core::gpt::parse_image(&a).unwrap();
    let v = &t.entries[1].1;
    let at = v.first_lba as usize * 512..(v.last_lba as usize + 1) * 512;
    assert!(a.len() == b.len() && a[..at.start] == b[..at.start] && a[at.end..] == b[at.end..], "outside p2 the cards differ");
    let (a, b) = (p2(Path::new(&theirs), &s.at("p2a")), p2(&s.card(), &s.at("p2b")));
    // What is in them, by the kernel's reader; every record, by the tool's own; and its check of both.
    let (x, y) = (tree(&mut mount(&a).unwrap()), tree(&mut mount(&b).unwrap()));
    println!("{} paths, {} bytes, {} attributes", x.len(), x.values().filter_map(|v| v.0.as_ref()).map(Vec::len).sum::<usize>(), x.values().map(|v| v.1.len()).sum::<usize>());
    assert!(x.len() > 5000 && x == y);
    let records = |v: &Path| {
        let clean = run("unafs", &["fsck", "-i", v.to_str().unwrap()]);
        assert!(clean.contains("volume is clean"), "{clean}");
        run("unafs", &["dump", "--records", "-i", v.to_str().unwrap()])
    };
    let (x, y) = (records(&a), records(&b));
    let timeless = |l: &str| ["Meta.ctime", "Meta.mtime", "Meta.atime"].iter().find_map(|t| l.split_once(&format!("{t} u64 = ")).map(|(a, _)| a.to_string())).unwrap_or(l.into());
    let mut n = 0;
    for (l, m) in x.lines().zip(y.lines()) {
        assert_eq!(timeless(l), timeless(m));
        n += 1;
    }
    assert_eq!(x.lines().count(), y.lines().count());
    println!("{n} records equal but for the times");
}
