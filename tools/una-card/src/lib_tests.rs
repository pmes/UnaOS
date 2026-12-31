// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// CARDSTRAIGHT (LEDGER SR2228): the straight road beside the old one, what a refusal leaves, and what a run that stops leaves. For a
// device: a loop device over a file of this test's own, asked for that file before it is written; and nothing else, ever.
use super::*;
use beside::Kind;
#[path = "../../../unaos/libs/sys/amber_core/tests/beside/mod.rs"]
mod beside;
use amber_core::block::MemBlock;
use std::cell::Cell;
use std::process::Command;
use std::time::SystemTime;

const MB: usize = 1 << 20;

struct Bench {
    dir: PathBuf,
}

impl Bench {
    fn new(tag: &str) -> Bench {
        let dir = std::env::temp_dir().join(format!("una-card-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("esp/EFI/BOOT")).unwrap();
        fs::write(dir.join("esp/EFI/BOOT/BOOTX64.EFI"), b"loader").unwrap();
        fs::write(dir.join("esp/kernel.elf"), vec![7u8; 100_000]).unwrap();
        fs::create_dir(dir.join("out")).unwrap();
        let b = Bench { dir };
        fs::write(b.at("p2"), volume()).unwrap();
        b
    }
    fn at(&self, p: &str) -> PathBuf {
        self.dir.join(p)
    }
    /// The names in out/, where cards are made.
    fn out(&self) -> Vec<String> {
        let mut v: Vec<_> = fs::read_dir(self.at("out")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }
    fn order<'a>(&self, trees: &'a [PathBuf], p2: P2<'a>, out: &'a Path) -> Order<'a> {
        Order { trees, p2, out, fat_mb: 40, skip: &[], date: Some(1_790_000_000), lba: 512, erase_foreign: false, dry: false }
    }
    fn trees(&self) -> Vec<PathBuf> {
        vec![self.at("esp")]
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// 6 MiB that are mostly holes, with something at both ends.
fn volume() -> Vec<u8> {
    let mut v = vec![0u8; 6 * MB];
    v[..5].copy_from_slice(b"UNAFS");
    v[3 * MB + 5] = 9;
    v[6 * MB - 1] = 1;
    v
}
fn fill(d: &mut dyn Block) -> Result<(), String> {
    let v = volume();
    for (i, b) in v.chunks(4096).enumerate().filter(|(_, b)| b.iter().any(|x| *x != 0)) {
        d.write(i as u64 * 8, b).map_err(|e| e.to_string())?;
    }
    d.flush().map_err(|e| e.to_string())
}
fn check(d: &mut dyn Block) -> Result<(), String> {
    let n = d.sectors();
    let b = read_vec(d, 0, n).map_err(|e| e.to_string())?;
    if b == volume() { Ok(()) } else { Err("p2 is another".into()) }
}

const PROC: &str = "/proc/self/mountinfo";
fn host<'a>(sync: &'a dyn Fn() -> io::Result<()>) -> Host<'a> {
    Host { mountinfo: PROC, sync }
}
fn fine() -> io::Result<()> {
    Ok(())
}

#[test]
fn both_roads_lay_one_card() {
    let b = Bench::new("roads");
    let (t, old, new) = (b.trees(), b.at("out/old.img"), b.at("out/new.img"));
    for lba in [512, 4096] {
        let said = make(Order { lba, ..b.order(&t, P2::File(&b.at("p2")), &old) }).unwrap();
        // A list of mounts that is not there is no matter for a file.
        let h = Host { mountinfo: "/nonexistent/mountinfo", sync: &fine };
        assert_eq!(make_on(Order { lba, ..b.order(&t, P2::Made { bytes: 6 * MB as u64, fill: &mut fill, check: &mut check }, &new) }, &h).unwrap(), said);
        assert!(fs::read(&old).unwrap() == fs::read(&new).unwrap(), "lba {lba}: two roads, two cards");
        assert_eq!(b.out(), ["new.img", "old.img"]);
        // p2 comes out of either as it went in; and never over a file that is there.
        let to = b.at("out/taken");
        assert!(take_p2(&new, &to).unwrap().contains("6 MiB from sector"));
        assert!(fs::read(&to).unwrap() == volume());
        assert!(take_p2(&new, &to).unwrap_err().contains("taken: "));
        fs::remove_file(&to).unwrap();
        assert!(take_p2(&b.at("p2"), &to).unwrap_err().contains("no table with one UnaFS partition") && !to.exists());
    }
}

/// Whatever can refuse without writing: the older card is the same file, bytes and time, and nothing stands beside it.
#[test]
fn what_is_refused_before_writing_leaves_all_as_it_was() {
    let b = Bench::new("before");
    let out = b.at("out/card.img");
    fs::write(&out, "an older card").unwrap();
    let old = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    File::options().write(true).open(&out).unwrap().set_modified(old).unwrap();
    let untouched = |why: &str, e: String| {
        assert!(e.contains(why), "{why}: {e}");
        assert_eq!((fs::read(&out).unwrap(), fs::metadata(&out).unwrap().modified().unwrap(), b.out()), (b"an older card".to_vec(), old, vec!["card.img".to_string()]), "{why}");
    };
    let t = b.trees();
    let p2 = b.at("p2");
    untouched("nothing: ", make(b.order(&t, P2::File(&b.at("nothing")), &out)).unwrap_err());
    fs::write(b.at("odd"), [0; 5000]).unwrap();
    untouched("not a whole number of 4 KiB blocks", make(b.order(&t, P2::File(&b.at("odd")), &out)).unwrap_err());
    untouched("p2 is not a whole number", make(b.order(&t, P2::Made { bytes: 512, fill: &mut fill, check: &mut check }, &out)).unwrap_err());
    fs::write(b.at("esp/big"), vec![1u8; 41 * MB]).unwrap();
    untouched("p1: ", make(b.order(&t, P2::File(&p2), &out)).unwrap_err());
    fs::remove_file(b.at("esp/big")).unwrap();
    fs::write(b.at("esp/a:b"), "").unwrap();
    untouched("a:b", make(b.order(&t, P2::File(&p2), &out)).unwrap_err());
    fs::remove_file(b.at("esp/a:b")).unwrap();
    // --dry too, and it says what would be.
    let said = make(Order { dry: true, ..b.order(&t, P2::File(&p2), &out) }).unwrap().join("\n");
    assert!(said.contains("UNAOS-UNAFS") && said.contains("would write: p2 (6 MiB), p1 (40 MiB), and last the partition table") && said.ends_with("--dry: nothing was written"), "{said}");
    untouched("", String::new());
    let e = make(b.order(&t, P2::File(&p2), &b.at("out"))).unwrap_err();
    assert!(e.contains("is a folder"), "{e}");
}

/// A run that stops while it writes: no card, no .part, and not the older one either.
#[test]
fn what_stops_while_writing_leaves_no_card() {
    let b = Bench::new("while");
    let (t, out) = (b.trees(), b.at("out/card.img"));
    let bytes = 6 * MB as u64;
    let mut stop = |_: &mut dyn Block| Err::<(), String>("the maker stopped".into());
    let mut spoil = |d: &mut dyn Block| {
        fill(d)?;
        d.write(6000, &[5; 512]).map_err(|e| e.to_string())
    };
    // The last: p1's file goes while the volume is made, so p1 cannot be written.
    let loader = b.at("esp/kernel.elf");
    let mut gone = |d: &mut dyn Block| fill(d).and_then(|()| fs::remove_file(&loader).map_err(|e| e.to_string()));
    for (why, f) in [("the maker stopped", &mut stop as &mut Step), ("does not hold: p2 is another", &mut spoil), ("p1: ", &mut gone)] {
        fs::write(&out, "an older card").unwrap();
        let e = make(b.order(&t, P2::Made { bytes, fill: f, check: &mut check }, &out)).unwrap_err();
        assert!(e.contains(why), "{why}: {e}");
        assert!(b.out().is_empty(), "{why}: {:?}", b.out());
    }
}

/// A sync that fails is told once. At each place in turn: the run ends there, asks no more, and leaves nothing.
#[test]
fn a_failed_sync_ends_the_run_and_is_not_asked_again() {
    let b = Bench::new("sync");
    let (t, out) = (b.trees(), b.at("out/card.img"));
    let mut n = 0;
    loop {
        let asked = Cell::new(0);
        let sync = || {
            asked.set(asked.get() + 1);
            if asked.get() == n + 1 { Err(io::Error::other("the disk could not keep it")) } else { Ok(()) }
        };
        let r = make_on(b.order(&t, P2::Made { bytes: 6 * MB as u64, fill: &mut fill, check: &mut check }, &out), &host(&sync));
        if r.is_ok() {
            assert_eq!((asked.get(), b.out()), (n, vec!["card.img".to_string()]));
            break;
        }
        assert_eq!(asked.get(), n + 1, "asked again after it failed: {r:?}");
        assert!(b.out().is_empty(), "sync {n}: {:?}, {r:?}", b.out());
        n += 1;
    }
    println!("{n} syncs in a run, each failed once");
    assert!(n >= 6, "p2 its own, p2, p1, the table, the folder before and after: {n}");
}

#[test]
fn a_part_left_by_a_killed_run_is_removed_and_said() {
    let b = Bench::new("stale");
    let (t, out) = (b.trees(), b.at("out/card.img"));
    fs::write(part_of(&out), "half").unwrap();
    let said = make(b.order(&t, P2::File(&b.at("p2")), &out)).unwrap();
    assert!(said[0].ends_with("card.img.part: left by a run that was cut off; removed"), "{said:?}");
    assert_eq!(b.out(), ["card.img"]);
    // One that is not to be removed stops the run, and nobody's file is written into.
    fs::create_dir(part_of(&out)).unwrap();
    assert!(make(b.order(&t, P2::File(&b.at("p2")), &out)).unwrap_err().contains("card.img.part"));
    assert!(out.exists());
    fs::write(b.at("theirs"), "x").unwrap();
    assert_eq!(new_file(&b.at("theirs"), 8).err().unwrap().kind(), io::ErrorKind::AlreadyExists);
}

/// The finished card is opened again: cut short, its table pointing elsewhere or gone, or p2 another, it is no card.
#[test]
fn a_card_that_does_not_hold_is_found() {
    let b = Bench::new("again");
    let (t, out) = (b.trees(), b.at("out/card.img"));
    make(b.order(&t, P2::File(&b.at("p2")), &out)).unwrap();
    let good = fs::read(&out).unwrap();
    let part = |sectors, name, kind| PartReq { kind, size: Size::Sectors(sectors), name, seed: b"x" };
    let plan = |fat: u64, two: PartKind| Plan::for_image(b"UNAOS-X86-CARD", &[part(fat, "UNAOS-ESP", PartKind::Esp), part(12288, "UNAOS-UNAFS", two)]).unwrap();
    let real = plan(40 * 2048, PartKind::UnaFS);
    let look = |c: &[u8], check: Option<&mut Step>| {
        fs::write(&out, c).unwrap();
        look_again(&out, &real, 512, check)
    };
    assert_eq!(look(&good, Some(&mut check)), Ok(()));
    let no = |c: &[u8], why: &str| {
        let e = look(c, Some(&mut check)).unwrap_err();
        assert!(e.contains("does not hold") && e.contains(why), "{why}: {e}");
    };
    no(&good[..good.len() - 512], "sectors and not");
    let longer = [&good[..], &[0; 512]].concat();
    no(&longer, "sectors and not");
    let (mut bad, p2) = (good.clone(), real.parts[1].first as usize * 512);
    bad[p2 + 3 * MB] ^= 1;
    no(&bad, "p2 is another");
    let mut bad = good.clone();
    bad[512] ^= 1;
    no(&bad, "its table");
    // Whole tables, and of another card.
    for (p, why) in [(plan(39 * 2048, PartKind::UnaFS), "puts p2 at"), (plan(40 * 2048, PartKind::Esp), "no UnaFS partition, or two")] {
        let mut bad = good.clone();
        for (l, d) in gpt::Image::build(real.disk_sectors, p.disk_guid, &p.parts.iter().map(|p| gpt::Entry::new(p.kind.type_guid(), p.guid, p.first, p.last, &p.name)).collect::<Vec<_>>()).unwrap().writes() {
            bad[l as usize * 512..][..d.len()].copy_from_slice(d);
        }
        no(&bad, why);
    }
}

/// What a device that failed at each stage holds: no table in any of its three places. A file of 0xFF stands for it, larger than
/// the card, and with the old table's second copy at its very end.
#[test]
fn a_device_that_failed_has_no_table() {
    let b = Bench::new("stages");
    let parts = [PartReq { kind: PartKind::Esp, size: Size::Sectors(40 * 2048), name: "UNAOS-ESP", seed: b"a" }, PartReq { kind: PartKind::UnaFS, size: Size::Sectors(12288), name: "UNAOS-UNAFS", seed: b"b" }];
    let plan = Plan::for_image(b"UNAOS-X86-CARD", &parts).unwrap();
    let mut files = HostTree::new();
    files.add_folder(&b.at("esp"), &|_| false).unwrap();
    let placed = files.plan(40 * 2048, &FormatParams { sectors_per_cluster: None, ..FormatParams::installer_esp(plan.parts[0].first) }).unwrap();
    let all = plan.disk_sectors as usize + 1000;
    let mut used = vec![0xFFu8; all * 512];
    // An old table, whole.
    for (l, d) in gpt::Image::build(all as u64, [7; 16], &[gpt::Entry::new([0xAF; 16], [9; 16], 2048, 4095, "photos")]).unwrap().writes() {
        used[l as usize * 512..][..d.len()].copy_from_slice(d);
    }
    let run = |stop: usize| {
        let mut dev = MemBlock::from_bytes(used.clone());
        // The flushes are where a stage ends: after the old table went, after p2 (its own and ours), after p1, in the table's.
        struct Stop<'a>(&'a mut MemBlock, usize);
        impl Block for Stop<'_> {
            fn sectors(&self) -> u64 {
                self.0.sectors()
            }
            fn read(&mut self, l: u64, b: &mut [u8]) -> Result<(), BlockError> {
                self.0.read(l, b)
            }
            fn write(&mut self, l: u64, b: &[u8]) -> Result<(), BlockError> {
                self.0.write(l, b)
            }
            fn flush(&mut self) -> Result<(), BlockError> {
                self.1 = self.1.checked_sub(1).ok_or(BlockError::Io)?;
                Ok(())
            }
        }
        let mut f = fill;
        let r = lay(&mut Stop(&mut dev, stop), &plan, 512, &mut Laying::Fill(&mut f), &files, &placed, true);
        (r, dev.data)
    };
    let whole = run(99);
    assert_eq!(whole.0, Ok(()));
    let mut stages = 0;
    let blank = |d: &[u8], at: usize, n: usize| d[at * 512..(at + n) * 512].iter().all(|b| *b == 0);
    for stop in 0.. {
        let (r, d) = run(stop);
        if r.is_ok() {
            break;
        }
        // Before the table itself is on its way there is nothing in the three places.
        let card_end = plan.disk_sectors as usize;
        if blank(&d, 0, 34) {
            assert!(blank(&d, all - 34, 34) && blank(&d, card_end - 34, 34), "stop {stop}: {r:?}");
            stages += 1;
        } else {
            assert!(r.unwrap_err().len() > 3, "the table was laid, and its flush failed");
        }
        assert!(d[card_end * 512..(all - TAIL as usize) * 512].iter().all(|b| *b == 0xFF), "written past the card");
    }
    assert!(stages >= 4, "{stages}");
    // Whole, it has the card's table, and nothing of the old one at the end; p2's holes are zeros.
    let d = whole.1;
    assert!(blank(&d, all - 34, 34));
    assert!(d[plan.parts[1].first as usize * 512..][..6 * MB] == volume()[..]);
}

/// A loop device over a file of this test's own.
struct Loop {
    dev: PathBuf,
    file: PathBuf,
}

impl Loop {
    fn new(file: PathBuf) -> Option<Loop> {
        if !cfg!(target_os = "linux") {
            return None;
        }
        let o = Command::new("losetup").args(["-f", "-P", "--show"]).arg(&file).output().ok()?;
        let dev = PathBuf::from(String::from_utf8(o.stdout).ok()?.trim());
        if !o.status.success() || !dev.starts_with("/dev") {
            return None;
        }
        // It is ours and no other, or this test goes no further.
        let behind = fs::read_to_string(Path::new("/sys/block").join(dev.file_name()?).join("loop/backing_file")).unwrap();
        assert_eq!(Path::new(behind.trim()), fs::canonicalize(&file).unwrap(), "{}", dev.display());
        Some(Loop { dev, file })
    }
    fn holds(&self) -> Vec<u8> {
        fs::read(&self.file).unwrap()
    }
}

impl Drop for Loop {
    fn drop(&mut self) {
        // Its partitions first, if a test told the kernel of one.
        let _ = Command::new("delpart").arg(&self.dev).arg("1").output();
        let _ = Command::new("losetup").arg("-d").arg(&self.dev).status();
    }
}

const NO_LOOP: &str = "no right to make a loop device";

#[test]
fn a_real_block_device_is_asked_and_then_written() {
    let b = Bench::new("loop");
    let t = b.trees();
    let image = b.at("p2");
    let p2 = || P2::File(&image);
    let size = 60 * MB;
    let mut disk = vec![0u8; size];
    disk[510..512].copy_from_slice(&[0x55, 0xAA]);
    disk[size / 2] = 3;
    fs::write(b.at("disk"), &disk).unwrap();
    let Some(l) = Loop::new(b.at("disk")) else { return test_fetch::skipped(NO_LOOP) };
    let make_l = |change: &dyn Fn(&mut Order)| {
        let mut o = b.order(&t, p2(), &l.dev);
        change(&mut o);
        make(o)
    };

    // Somebody's: refused, and as it was. --dry says so and what is there.
    let e = make_l(&|_| ()).unwrap_err();
    assert!(e.contains("it holds an MBR partition table") && e.contains("--erase-foreign-disk"), "{e}");
    let said = make_l(&|o| o.dry = true).unwrap().join("\n");
    for s in [format!("{}: a device of {} sectors (60 MiB)", l.dev.display(), size / 512), "it holds an MBR partition table".into(), "it would be refused: it holds an MBR".into(), "zeros over the old table, both copies".into(), "nothing was written".into()] {
        assert!(said.contains(&s), "{s}: {said}");
    }
    let said = make_l(&|o| (o.dry, o.erase_foreign) = (true, true)).unwrap().join("\n");
    assert!(!said.contains("refused"), "{said}");
    // Too small, even with the flag.
    let e = make_l(&|o| (o.fat_mb, o.erase_foreign) = (80, true)).unwrap_err();
    assert!(e.contains(&format!("{} sectors, and the card needs", size / 512)), "{e}");
    // Nobody can say whether it is mounted.
    let mut o = b.order(&t, p2(), &l.dev);
    o.erase_foreign = true;
    let e = make_on(o, &Host { mountinfo: "/nonexistent/mountinfo", sync: &fine }).unwrap_err();
    assert!(e.contains("cannot tell whether it is mounted"), "{e}");
    assert!(l.holds() == disk, "a refusal wrote to the device");

    // With the flag it is written; then it is a card of ours, and is written again without one.
    let said = make_l(&|o| o.erase_foreign = true).unwrap().join("\n");
    assert!(said.contains("it holds an MBR partition table") && said.contains("GPT GUIDs of its own"), "{said}");
    let first = l.holds();
    // The middle of the disk is inside p1 or p2, or behind the card: what p2 covers holds nothing of the old.
    assert_eq!(first.len(), size);
    let said = make_l(&|_| ()).unwrap().join("\n");
    assert!(said.contains("it holds a card of una-card"), "{said}");
    let second = l.holds();
    let serial = |d: &[u8]| d[2048 * 512 + 67..][..4].to_vec();
    assert_ne!(serial(&first), serial(&second), "written twice, one identity");
    // Its p2 is the file card's, holes and all; past the card, zeros at the end where a second table could be.
    let taken = b.at("taken");
    take_p2(&l.dev, &taken).unwrap();
    assert!(fs::read(&taken).unwrap() == volume());

    // A sync that fails on it: no table, and it says so.
    let n = Cell::new(0);
    let sync = || {
        n.set(n.get() + 1);
        if n.get() == 3 { Err(io::Error::other("no")) } else { Ok(()) }
    };
    let e = make_on(b.order(&t, p2(), &l.dev), &host(&sync)).unwrap_err();
    assert!(e.contains("the device holds no whole card, and no partition table") && n.get() == 3, "{e}");
    assert!(l.holds()[..34 * 512].iter().all(|b| *b == 0) && l.dev.exists());
}

/// In part mounted: refused, and nothing written. Its first partition is given a file system this kernel knows, and is mounted
/// only to read.
#[test]
fn a_mounted_device_is_refused() {
    let b = Bench::new("mounted");
    let (t, img) = (b.trees(), b.at("disk"));
    make(b.order(&t, P2::File(&b.at("p2")), &img)).unwrap();
    let Some(l) = Loop::new(img) else { return test_fetch::skipped(NO_LOOP) };
    let p1 = PathBuf::from(format!("{}p1", l.dev.display()));
    fs::create_dir(b.at("mnt")).unwrap();
    let done = |c: &mut Command| c.output().is_ok_and(|o| o.status.success());
    // A kernel that does not read a GPT is told where p1 is.
    if !p1.exists() {
        done(Command::new("addpart").arg(&l.dev).args(["1", "2048", "81920"]));
    }
    // A partition is no disk.
    if p1.exists() {
        let e = make(b.order(&t, P2::File(&b.at("p2")), &p1)).unwrap_err();
        assert!(e.contains("it is a partition, and a card is a whole disk"), "{e}");
    }
    if !p1.exists() || !done(Command::new("mkfs.ext4").args(["-q", "-F"]).arg(&p1)) || !done(Command::new("mount").args(["-t", "ext4", "-o", "ro"]).arg(&p1).arg(b.at("mnt"))) {
        return test_fetch::skipped("no partitions of loop devices here, no mkfs.ext4, or no right to mount");
    }
    let before = l.holds();
    let r = make(b.order(&t, P2::File(&b.at("p2")), &l.dev));
    let s = twins::resalt(&l.dev, false);
    let _ = Command::new("umount").arg(b.at("mnt")).status();
    let e = r.unwrap_err();
    assert!(e.contains("it, or a part of it, is mounted at ") && e.contains("mnt"), "{e}");
    assert!(s.unwrap_err().contains("is mounted at "));
    assert!(l.holds() == before);
}

// CARDBESIDE (LEDGER SR2242): disks that are not ours alone. The first FAT on such a disk may be Apple's.
const LAYOUTS: [&[Kind]; 4] = [&beside::BESIDE_MACOS, &beside::OURS_FIRST, &beside::TWO_FATS_OF_OURS, &beside::SECOND_FAT_FIRST];

/// p2 is found by its type, in whatever slot; and what is taken out of the disk is ours to the byte.
#[test]
fn p2_is_found_by_what_it_is_and_not_by_its_place() {
    let b = Bench::new("beside-p2");
    for kinds in LAYOUTS {
        let d = beside::disk(kinds, &volume());
        let total = d.data.len() as u64 / SECTOR;
        let want = (d.first(Kind::OurVolume), volume().len() as u64 / SECTOR);
        assert_eq!(find_p2(&mut MemBlock::from_bytes(d.data.clone()), total, 512), Ok(want), "{kinds:?}");
        let (disk, to) = (b.at("disk"), b.at("taken"));
        fs::write(&disk, &d.data).unwrap();
        assert!(take_p2(&disk, &to).unwrap().contains(&format!("from sector {}", want.0)));
        assert!(fs::read(&to).unwrap() == volume());
        fs::remove_file(&to).unwrap();

        // The self-check: at the place its plan says, it is content, whatever stands before; at another it is not.
        let mut plan = Plan::for_image(b"x", &[PartReq { kind: PartKind::Esp, size: Size::Sectors(40 * 2048), name: "a", seed: b"a" }, PartReq { kind: PartKind::UnaFS, size: Size::Sectors(want.1), name: "b", seed: b"b" }]).unwrap();
        plan.disk_sectors = total;
        (plan.parts[1].first, plan.parts[1].last) = (want.0, want.0 + want.1 - 1);
        assert_eq!(look_again(&disk, &plan, 512, Some(&mut check)), Ok(()), "{kinds:?}");
        (plan.parts[1].first, plan.parts[1].last) = (want.0 + 2048, want.0 + 2048 + want.1 - 1);
        assert!(look_again(&disk, &plan, 512, Some(&mut check)).unwrap_err().contains("puts p2 at"));
    }
    // None, or two: neither is guessed.
    for kinds in [&[Kind::TheirEsp, Kind::TheirVolume, Kind::OurEsp][..], &[Kind::OurVolume, Kind::TheirEsp, Kind::OurVolume]] {
        let d = beside::disk(kinds, &volume());
        fs::write(b.at("disk"), &d.data).unwrap();
        assert!(take_p2(&b.at("disk"), &b.at("taken")).unwrap_err().contains("no table with one UnaFS partition"), "{kinds:?}");
        assert!(!b.at("taken").exists());
    }
}

/// Neither resalt nor the guard of `-o <device>` takes such a disk for a card, and both say what is on it.
#[test]
fn a_disk_that_is_not_ours_alone_is_no_card() {
    let b = Bench::new("beside-card");
    for kinds in LAYOUTS {
        let d = beside::disk(kinds, &volume());
        let names: Vec<String> = kinds.iter().map(|k| match k {
            Kind::TheirEsp => "EFI System Partition (esp, 40 MiB)",
            Kind::TheirVolume => "Macintosh HD (other, 3 MiB)",
            Kind::OurEsp | Kind::OurSecondEsp => "UNAOS-ESP (esp, 40 MiB)",
            Kind::OurVolume => "UNAOS-UNAFS (unafs, 6 MiB)",
        }.to_string()).collect();
        let found = format!("a GPT that una-card did not write, with {} partitions: {}", names.len(), names.join(", "));
        assert_eq!(device::holds(&mut MemBlock::from_bytes(d.data.clone())), Ok(device::Holds::Foreign(found.clone())));
        let f = b.at("disk");
        fs::write(&f, &d.data).unwrap();
        for dry in [true, false] {
            let e = twins::resalt(&f, dry).unwrap_err();
            assert!(e.contains("not UNAOS-ESP and UNAOS-UNAFS alone") && e.contains(&found) && e.ends_with("the card is untouched"), "{e}");
        }
        assert!(fs::read(&f).unwrap() == d.data, "{kinds:?}: written to");
    }
}

/// The same on a real block device: Apple's partition first, ours behind. Refused, unchanged; erased only when that is said.
#[test]
fn a_disk_beside_macos_is_not_overwritten() {
    let b = Bench::new("beside-loop");
    let (t, p2) = (b.trees(), b.at("p2"));
    for kinds in LAYOUTS {
        let d = beside::disk(kinds, &volume());
        fs::write(b.at("disk"), &d.data).unwrap();
        let Some(l) = Loop::new(b.at("disk")) else { return test_fetch::skipped(NO_LOOP) };
        let e = make(b.order(&t, P2::File(&p2), &l.dev)).unwrap_err();
        assert!(e.contains("it holds a GPT that una-card did not write") && e.contains("UNAOS-ESP (esp") && e.contains("--erase-foreign-disk"), "{e}");
        assert!(l.holds() == d.data, "{kinds:?}: a refusal wrote to the disk");
        let said = make(Order { dry: true, ..b.order(&t, P2::File(&p2), &l.dev) }).unwrap().join("\n");
        assert!(said.contains("it would be refused: it holds a GPT") && l.holds() == d.data, "{said}");
        make(Order { erase_foreign: true, ..b.order(&t, P2::File(&p2), &l.dev) }).unwrap();
        assert_eq!(device::holds(&mut MemBlock::from_bytes(l.holds()[..].to_vec())), Ok(device::Holds::OurCard));
    }
}
