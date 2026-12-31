// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SELFFAT (LEDGER SR2163). A tree laid by `fat32_tree` against the specification as `fat32_check` reads it, every file
//! byte for byte; each check of the judge seen to refuse; and the same volume before dosfstools and mtools.
#[path = "../../../test_fetch.rs"]
mod test_fetch;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use amber_core::block::{Block, MemBlock, SparseBlock};
use amber_core::fat32_check::{Checked, check};
use amber_core::fat32_format::{self, FormatParams};
use amber_core::fat32_tree::{Laid, Tree, TreeError};
use amber_core::file_block::FileBlock;

type Files = BTreeMap<String, Vec<u8>>;

fn params(spc: Option<u8>) -> FormatParams {
    FormatParams { sectors_per_cluster: spc, ..FormatParams::installer_esp(2048) }
}

fn bytes(seed: usize, n: usize) -> Vec<u8> {
    (0..n).map(|i| (i.wrapping_mul(31) ^ (i >> 9) ^ seed) as u8).collect()
}

/// A name with a character past U+FFFF, two UTF-16 units. mtools cannot match it, on a volume of mkfs.vfat's own neither (the
/// kernel seat's host, 2026-12-30), so its bytes are judged by our reader alone; fsck.fat judges the volume it is on.
const NOT_FOR_MTOOLS: &str = "caf\u{e9} \u{4e00}\u{1f600}.txt";

fn card() -> Files {
    let mut f = Files::new();
    for (i, (p, n)) in [
        ("EFI/BOOT/BOOTX64.EFI", 3 * 1024 * 1024 + 7), // over one piece, not a whole sector
        ("kernel.elf", 4096),                          // whole clusters
        ("SRC.TGZ", 1 << 20),                          // one piece
        ("empty.txt", 0),
        ("README-VM.txt", 1),
        ("readme-vm.md", 513),
        ("README-VMs.txt", 512),
        (".cargo/config.toml", 5),
        ("a.b.c", 6),
        ("system/trust/roots.pem", 700),
        (NOT_FOR_MTOOLS, 9),
        ("thirteen.char", 13),
        ("thirteen.chars", 14),
        ("UPPER", 1),
        ("with space", 2),
    ]
    .into_iter()
    .enumerate()
    {
        f.insert(p.into(), bytes(i, n));
    }
    f.insert("n".repeat(255), bytes(1, 77));
    for i in 0..300 {
        f.insert(format!("many/module number {i}.ko"), bytes(i, i));
    }
    f
}

fn tree<'a>(files: impl Iterator<Item = (&'a String, &'a Vec<u8>)>) -> (Tree, Vec<&'a [u8]>) {
    let (mut t, mut ids) = (Tree::new(), Vec::new());
    for (p, d) in files {
        t.file(p, d.len() as u64, ids.len()).unwrap();
        ids.push(&d[..]);
    }
    (t, ids)
}

fn lay(files: &Files, vol: &mut dyn Block, spc: Option<u8>) -> Laid {
    let (t, ids) = tree(files.iter());
    let plan = t.plan(vol.sectors(), &params(spc)).unwrap();
    plan.write(vol, &mut |id, at, buf| {
        buf.copy_from_slice(&ids[id][at as usize..][..buf.len()]);
        true
    })
    .unwrap()
}

fn read_back(vol: &mut dyn Block, c: &Checked) -> Files {
    c.files
        .iter()
        .map(|f| {
            let mut d = Vec::new();
            c.read(vol, f, &mut |b| d.extend_from_slice(b)).unwrap();
            (f.path.clone(), d)
        })
        .collect()
}

#[test]
fn a_tree_reads_back_whole_at_every_cluster_size() {
    let files = card();
    for (mib, spc) in [(64u64, None), (128, None), (260, None), (261, None), (9 * 1024, None), (17 * 1024, None), (40 * 1024, None), (512, Some(2)), (1024, Some(4))] {
        let mut vol = SparseBlock::new(mib * 2048);
        let laid = lay(&files, &mut vol, spc);
        let c = check(&mut vol).unwrap_or_else(|e| panic!("{mib} MiB: {e}"));
        assert!(read_back(&mut vol, &c) == files, "{mib} MiB");
        // The table of the spec, "FAT Volume Initialization": 512 B to 260 MB, 4 KiB to 8 GB, 8 to 16, 16 to 32, 32 above.
        let want = spc.map_or(match mib { ..=260 => 1, ..=8192 => 8, ..=16384 => 16, ..=32768 => 32, _ => 64 }, u32::from);
        assert_eq!((c.sectors_per_cluster, c.hidden, &c.label), (want, 2048, b"UNAOS      "));
        assert_eq!(c.data_start % want.min(32), 0, "{mib} MiB: the data area starts inside a cluster");
        assert_eq!((laid.volume_id, laid.free_clusters), (c.volume_id, c.free));
        // By hand: every file and folder rounded up to clusters is all that is used.
        let b = want as usize * 512;
        let whole = |n: usize| n.div_ceil(b);
        let used: usize = files.values().map(|d| whole(d.len())).sum::<usize>() + c.folders.len();
        let folder_extra = c.clusters as usize - c.free as usize - used; // the root, and what folders need past one cluster
        assert!((1..=1 + 300 * 4 * 32 / b).contains(&folder_extra), "{mib} MiB: {folder_extra}");
        // Each file is one run.
        assert!(c.files.iter().all(|f| f.clusters.windows(2).all(|w| w[1] == w[0] + 1)));
    }
}

/// The date moves the time fields of the entries and not one byte else: not the serial, not a long name's slot.
#[test]
fn a_date_moves_the_date_fields_and_nothing_else() {
    let files = card();
    let lay = |date: Option<u64>| {
        let (mut t, ids) = tree(files.iter());
        date.into_iter().for_each(|d| t.date(d));
        let mut vol = MemBlock::new(64 * 2048);
        let laid = t.plan(vol.sectors(), &params(None)).unwrap().write(&mut vol, &mut |id, at, buf| {
            buf.copy_from_slice(&ids[id][at as usize..][..buf.len()]);
            true
        });
        let c = check(&mut vol).unwrap();
        (vol.data, laid.unwrap(), c)
    };
    let (none, laid, c) = lay(None);
    let (day, day_laid, _) = lay(Some(1_798_642_625)); // 2026-12-30 14:57:05
    assert_eq!(laid, day_laid);
    assert!(day == lay(Some(1_798_642_625)).0 && day == lay(Some(1_798_642_624)).0, "one build, one volume; FAT's step is two seconds");
    let u16at = |v: &[u8], o: usize| u16::from_le_bytes([v[o], v[o + 1]]);
    let (time, date) = (14 << 11 | 57 << 5 | 2, 46 << 9 | 12 << 5 | 30);
    // Every entry, by hand: the folders lie in front, from the start of the data to the first file.
    let from = c.data_start as usize * 512;
    let to = from + (c.files.iter().flat_map(|f| &f.clusters).min().unwrap() - 2) as usize * c.sectors_per_cluster as usize * 512;
    let (mut entries, mut want) = (0, none.clone());
    for e in (from..to).step_by(32).filter(|&e| none[e] != 0 && none[e + 11] != 0x0F) {
        let label = none[e + 11] == 0x08;
        for (at, v, was) in [(22, time, 0), (24, date, 0x21), (14, time, 0), (16, date, 0x21), (18, date, 0x21)] {
            let (v, was) = if label && at < 22 { (0u16, 0) } else { (v, was) };
            assert_eq!(u16at(&none, e + at), was, "entry at {e}, byte {at}");
            want[e + at..e + at + 2].copy_from_slice(&v.to_le_bytes());
        }
        entries += 1;
    }
    assert_eq!(entries, 1 + files.len() + 3 * c.folders.len(), "the label, every file and folder, and each folder's two dots");
    assert!(day == want);
    // The ends of what FAT can say, and the days a calendar gets wrong.
    let last = (23 << 11 | 59 << 5 | 29, 127 << 9 | 12 << 5 | 31);
    for (unix, want) in [
        (0, (0, 0x21)),
        (315_532_799, (0, 0x21)),
        (315_532_802, (1, 0x21)),
        (951_782_400, (0, 20 << 9 | 2 << 5 | 29)),                           // 2000-02-29
        (4_107_542_399, (23 << 11 | 59 << 5 | 29, 120 << 9 | 2 << 5 | 28)), // 2100-02-28 23:59:59, and the next second:
        (4_107_542_400, (0, 120 << 9 | 3 << 5 | 1)),                         // 2100 has no 29th
        (4_354_819_199, last),
        (4_354_819_200, last),
        (u64::MAX, last),
    ] {
        let v = lay(Some(unix)).0;
        assert_eq!((u16at(&v, from + 22), u16at(&v, from + 24)), want, "{unix}");
    }
}

#[test]
fn short_names_are_the_specs() {
    let files = card();
    let mut vol = SparseBlock::new(128 * 2048);
    lay(&files, &mut vol, None);
    let c = check(&mut vol).unwrap();
    let of = |p: &str| c.files.iter().find(|f| f.path == p).unwrap_or_else(|| panic!("{p}")).short.clone();
    for (long, short) in [
        ("EFI/BOOT/BOOTX64.EFI", "BOOTX64.EFI"),
        ("kernel.elf", "KERNEL.ELF"),
        ("SRC.TGZ", "SRC.TGZ"),
        ("readme-vm.md", "README~1.MD"),
        ("README-VM.txt", "README~1.TXT"),
        ("README-VMs.txt", "README~2.TXT"),
        (".cargo/config.toml", "CONFIG~1.TOM"),
        ("a.b.c", "AB~1.C"),
        ("caf\u{e9} \u{4e00}\u{1f600}.txt", "CAF___~1.TXT"),
        ("with space", "WITHSP~1"),
        ("many/module number 0.ko", "MODULE~1.KO"),
        ("many/module number 99.ko", "MODU~300.KO"),
    ] {
        assert_eq!(of(long), short, "{long}");
    }
}

/// The specification's own example, "The quick brown.fox", as raw bytes made by another program (the checksum in the C form
/// the text gives: shift right, the low bit into bit 7). The writer and the judge share the checksum and the offsets of a
/// long name, so neither can find the other wrong here.
#[test]
fn a_long_name_is_the_specs_bytes() {
    let want: [u8; 64] = [
        0x42, 0x77, 0x00, 0x6e, 0x00, 0x2e, 0x00, 0x66, 0x00, 0x6f, 0x00, 0x0f, 0x00, 0x07, 0x78, 0x00,
        0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff,
        0x01, 0x54, 0x00, 0x68, 0x00, 0x65, 0x00, 0x20, 0x00, 0x71, 0x00, 0x0f, 0x00, 0x07, 0x75, 0x00,
        0x69, 0x00, 0x63, 0x00, 0x6b, 0x00, 0x20, 0x00, 0x62, 0x00, 0x00, 0x00, 0x72, 0x00, 0x6f, 0x00,
    ];
    let mut vol = SparseBlock::new(64 * 2048);
    lay(&Files::from([("The quick brown.fox".into(), vec![1])]), &mut vol, None);
    let at = check(&mut vol).unwrap().data_start as u64;
    let root = vol.sector(at);
    assert_eq!(root[32..96], want);
    assert_eq!(&root[96..107], b"THEQUI~1FOX");
}

#[test]
fn the_same_files_give_the_same_bytes() {
    let files = card();
    let mut one = MemBlock::new(64 * 2048);
    lay(&files, &mut one, None);
    // Named in the opposite order, on a medium full of something else.
    let mut two = MemBlock::from_bytes(vec![0xAA; one.data.len()]);
    let (t, ids) = tree(files.iter().rev());
    let plan = t.plan(two.sectors(), &params(None)).unwrap();
    plan.write(&mut two, &mut |id, at, buf| {
        buf.copy_from_slice(&ids[id][at as usize..][..buf.len()]);
        true
    })
    .unwrap();
    let c = check(&mut two).unwrap();
    let used = (c.data_start + (c.clusters - c.free) * c.sectors_per_cluster) as usize * 512;
    assert!(one.data[..used] == two.data[..used], "the two volumes differ in what they hold");

    // After a file's last byte its cluster is zero, whatever was written before it.
    for f in c.files.iter().filter(|f| f.size > 0) {
        let last = (c.data_start + *f.clusters.last().unwrap() - 2) as usize * 512;
        assert!(two.data[last + (f.size as usize - 1) % 512 + 1..last + 512].iter().all(|&b| b == 0), "{}", f.path);
    }

    // One byte of one file, or one name, is another serial.
    let mut other = files.clone();
    other.get_mut("kernel.elf").unwrap()[9] ^= 1;
    let mut three = SparseBlock::new(64 * 2048);
    assert_ne!(lay(&other, &mut three, None).volume_id, c.volume_id);
    let mut other = files.clone();
    let d = other.remove("UPPER").unwrap();
    other.insert("UPPEP".into(), d);
    assert_ne!(lay(&other, &mut three, None).volume_id, c.volume_id);
}

#[test]
fn folders_lie_over_one_another_and_names_ignore_case() {
    let mut t = Tree::new();
    t.file("EFI/BOOT/a.txt", 1, 0).unwrap();
    t.folder("efi/empty folder").unwrap();
    t.file("efi/boot/A.TXT", 2, 1).unwrap();
    let mut vol = SparseBlock::new(64 * 2048);
    t.plan(vol.sectors(), &params(None)).unwrap().write(&mut vol, &mut |id, _, b| (b.fill(id as u8), true).1).unwrap();
    let c = check(&mut vol).unwrap();
    assert_eq!(c.folders, ["EFI", "EFI/BOOT", "EFI/empty folder"]);
    assert_eq!(read_back(&mut vol, &c), Files::from([("EFI/BOOT/A.TXT".to_string(), vec![1, 1])]));
}

#[test]
fn what_cannot_be_laid_is_refused_before_a_sector_is_written() {
    let mut t = Tree::new();
    for bad in ["", "/a", "a//b", "a/", ".", "a/..", "a.", "a ", "a:b", "a?", "tab\t", "x\\y", &"n".repeat(256), &"\u{1f600}".repeat(128)] {
        assert_eq!(t.file(bad, 1, 0), Err(TreeError::BadName(bad.into())), "{bad:?}");
    }
    assert_eq!(t.file("big", 1 << 32, 0), Err(TreeError::TooLarge("big".into())));
    t.file("f", u32::MAX as u64, 0).unwrap();
    assert_eq!(t.file("F/x", 1, 0), Err(TreeError::FileAndFolder("F/x".into())));
    assert_eq!(t.folder("F"), Err(TreeError::FileAndFolder("F".into())));
    t.folder("d").unwrap();
    assert_eq!(t.file("D", 1, 0), Err(TreeError::FileAndFolder("D".into())));

    // To the cluster: a volume filled whole is laid and judged, one cluster more is refused.
    let g = fat32_format::Geometry::new(64 * 2048, 1).unwrap();
    let room = (g.count_of_clusters as u64 - 1) * 512; // less the root folder
    for (more, fits) in [(0, true), (1, false)] {
        let mut t = Tree::new();
        t.file("FILL", room + more, 0).unwrap();
        match t.plan(64 * 2048, &params(None)) {
            Err(e) => assert!(!fits && e == TreeError::Full { need: g.count_of_clusters as u64 + 1, have: g.count_of_clusters as u64 }, "{e}"),
            Ok(p) => {
                assert!(fits);
                let mut vol = MemBlock::new(64 * 2048);
                assert_eq!(p.write(&mut vol, &mut |_, _, _| true).unwrap().free_clusters, 0);
                assert_eq!(check(&mut vol).unwrap().free, 0);
            }
        }
    }
    assert!(matches!(Tree::new().plan(65_000, &params(None)), Err(TreeError::Fat(_))));
    let mut t = Tree::new();
    t.file("gone", 5, 0).unwrap();
    let mut vol = SparseBlock::new(64 * 2048);
    assert_eq!(t.plan(vol.sectors(), &params(None)).unwrap().write(&mut vol, &mut |_, _, _| false), Err(TreeError::Unread("gone".into())));
    let mut t = Tree::new();
    for i in 0..65_535 {
        t.file(&format!("F{i}"), 0, 0).unwrap();
    }
    assert!(t.plan(1 << 21, &params(None)).is_ok(), "65,535 names and the label");
    t.file("ONEMORE", 0, 0).unwrap();
    assert_eq!(t.plan(1 << 21, &params(None)).err(), Some(TreeError::FolderTooLarge(String::new())));
}

/// Every check of the judge refuses the one thing it is there for.
#[test]
fn the_judge_sees_each_fault() {
    // Root: label, one long name in two slots with its entry, SUB, TWO. SUB: . .. and a file.
    let files = Files::from([("a longer name.txt".to_string(), bytes(1, 1500)), ("SUB/X".into(), bytes(2, 10)), ("TWO".into(), bytes(3, 600))]);
    let mut good = MemBlock::new(64 * 2048);
    lay(&files, &mut good, None);
    let c = check(&mut good).unwrap();
    let (fat, data) = (32 * 512, c.data_start as usize * 512);
    let fat2 = fat + (data - fat) / 2;
    let root = data;
    let entry = |name: &[u8]| (0..16).map(|i| root + i * 32).find(|&o| good.data[o..].starts_with(name) && good.data[o + 11] != 0x0F).unwrap();
    let (long, sub, two) = (entry(b"ALONGE~1TXT"), entry(b"SUB "), entry(b"TWO "));
    let sub_at = data + 512; // cluster 3: folders come first
    assert!(good.data[sub_at..].starts_with(b".          "));
    let first = |o: usize| u16::from_le_bytes([good.data[o + 26], good.data[o + 27]]) as usize;
    let (cl, ct) = (first(long), first(two));

    let boot = |at: usize, v: &[u8]| vec![(at, v.to_vec()), (6 * 512 + at, v.to_vec())]; // with its backup
    let both = |c: usize, v: u32| vec![(fat + c * 4, v.to_le_bytes().to_vec()), (fat2 + c * 4, v.to_le_bytes().to_vec())];
    let one = |at: usize, v: &[u8]| vec![(at, v.to_vec())];
    let free = u32::from_le_bytes(good.data[512 + 488..512 + 492].try_into().unwrap());
    let faults: Vec<(Vec<(usize, Vec<u8>)>, &str)> = vec![
        (boot(510, &[0]), "55 AA"),
        (boot(0, &[0]), "BS_jmpBoot"),
        (boot(12, &[4]), "BytsPerSec"),
        (boot(13, &[3]), "SecPerClus"),
        (boot(13, &[128]), "SecPerClus"),
        (boot(14, &[8]), "RsvdSecCnt"),
        (boot(16, &[1]), "NumFATs"),
        (boot(17, &[1]), "RootEntCnt"),
        (boot(21, &[0]), "BPB_Media"),
        (boot(32, &[1]), "TotSec32"),
        (boot(40, &[1]), "ExtFlags"),
        (boot(48, &[2]), "BPB_FSInfo"),
        (boot(50, &[7]), "BkBootSec"),
        (boot(52, &[1]), "BPB_Reserved"),
        (boot(66, &[0]), "BootSig"),
        (boot(82, b"FAT16"), "FilSysType"),
        (boot(13, &[2]), "another FAT"),
        (boot(36, &[1, 0]), "too short"),
        (boot(36, &[0, 0, 1]), "no room for data"),
        (one(6 * 512 + 67, &[9]), "backup boot sectors"),
        (boot(512, &[0]), "FSInfo signatures"),
        (boot(512 + 484, &[0]), "FSInfo signatures"),
        (boot(512 + 511, &[0]), "FSInfo signatures"),
        (boot(512 + 100, &[1]), "FSInfo reserved"),
        (boot(512 + 488, &(free - 1).to_le_bytes()), "FSI_Free_Count"),
        (boot(512 + 492, &2u32.to_le_bytes()), "FSI_Nxt_Free"),
        (one(fat2 + 40, &[1]), "two FATs differ"),
        (both(0, 0x0FFF_FFF0), "media byte"),
        (both(1, 0x07FF_FFFF), "not closed clean"),
        (both(c.clusters as usize + 2, 1), "past the last cluster"),
        (both(5000, 0x0FFF_FFFF), "in no file"),
        (both(ct, cl as u32), "in two chains"),
        (both(ct, 0), "outside the volume"),
        (both(ct, 0x0FFF_FFFF), "600 bytes in 1 clusters"),
        (one(two + 28, &[0, 0]), "size 0 at cluster"),
        (one(two + 12, &[0x18]), "reserved bits"),
        (one(two + 11, &[0x60]), "reserved bits"),
        (one(two + 24, &[0x20, 0]), "a date"),
        (one(two, b"two"), "short name"),
        (one(two, b" "), "short name"),
        (one(two, &[0xE5]), "deleted"),
        (one(two, b"SUB"), "there twice"),
        (one(two + 32 * 3, b"JUNK"), "after the end"),
        (one(sub + 28, &[1]), "folder with a size"),
        (one(root + 11, &[0x28]), "volume label where"),
        (one(root, b"OTHER"), "label is not the boot"),
        (one(sub_at + 26, &[9]), "not . and .."),
        (one(sub_at + 32 + 26, &[2]), "not . and .."),
        (one(sub_at + 32, b"X          \x20"), "not . and .."),
        (one(sub_at + 64 + 11, &[0x08]), "volume label where"),
        (one(long - 32 + 13, &[0]), "of another name"),
        (vec![(long - 32 + 13, vec![0]), (long - 64 + 13, vec![0])], "another's"),
        (one(long - 32, &[2]), "out of its order"),
        (one(long - 64, &[2]), "long-name order"),
        (one(long - 64 + 12, &[1]), "LDIR_Type"),
        (one(long - 64 + 28, &[0, 0]), "a long name's end"),
        (one(long - 64 + 1, b":"), "is no name"),
        (one(long, &[0; 32]), "after the end"),
    ];
    for (changes, why) in faults {
        let mut bad = good.clone();
        for (at, v) in &changes {
            bad.data[*at..at + v.len()].copy_from_slice(v);
        }
        assert!(bad != good, "{why}: nothing was changed");
        let e = check(&mut bad).err().unwrap_or_else(|| panic!("{why}: not seen, {changes:?}"));
        assert!(e.contains(why), "{why:?} expected: {e}");
    }
}

fn tool(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).chain(["/usr/sbin".into(), "/sbin".into()]).map(|d| d.join(name)).find(|p| p.is_file())
}

fn run(tool: &Path, args: &[&str]) -> String {
    let o = Command::new(tool).args(args).env("MTOOLS_SKIP_CHECK", "1").output().unwrap();
    let t = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(o.status.success(), "{tool:?} {args:?}: {t}");
    t
}

/// fsck.fat finds nothing, mtools copies every file out equal but the one it cannot name ([`NOT_FOR_MTOOLS`]), and mkfs.vfat gives a volume of this size the same cluster
/// size and reserved sectors.
#[test]
fn dosfstools_and_mtools_read_the_volume() {
    let (Some(fsck), Some(mkfs), Some(mcopy)) = (tool("fsck.fat"), tool("mkfs.vfat"), tool("mcopy")) else {
        return test_fetch::skipped("fsck.fat, mkfs.vfat and mcopy are not all installed");
    };
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("fat32-tree-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("out")).unwrap();
    let files = card();
    for mib in [128u64, 512] {
        let (ours, theirs) = (dir.join("ours.img"), dir.join("theirs.img"));
        for p in [&ours, &theirs] {
            std::fs::File::create(p).unwrap().set_len(mib << 20).unwrap();
        }
        let mut vol = FileBlock::open_rw(&ours).unwrap();
        lay(&files, &mut vol, None);
        let c = check(&mut vol).unwrap();
        let t = run(&fsck, &["-n", "-v", ours.to_str().unwrap()]);
        assert!(!t.contains("differ") && !t.contains("wrong") && !t.contains("Dirty"), "{t}");
        assert!(files.contains_key(NOT_FOR_MTOOLS) && c.files.iter().any(|f| f.path == NOT_FOR_MTOOLS));
        println!("{mib} MiB: {} files by mcopy; not {NOT_FOR_MTOOLS:?}, a name mtools cannot match", files.len() - 1);
        for (p, d) in files.iter().filter(|(p, _)| *p != NOT_FOR_MTOOLS) {
            let to = dir.join("out/f");
            run(&mcopy, &["-n", "-o", "-i", ours.to_str().unwrap(), &format!("::/{p}"), to.to_str().unwrap()]);
            assert!(std::fs::read(&to).unwrap() == *d, "{p}");
        }
        run(&mkfs, &["-F", "32", "-n", "UNAOS", theirs.to_str().unwrap()]);
        let b = std::fs::read(&theirs).unwrap();
        println!("{mib} MiB: spc {} reserved {} fat {}, ours {} 32 {}", b[13], b[14], u32::from_le_bytes(b[36..40].try_into().unwrap()), c.sectors_per_cluster, (c.data_start - 32) / 2);
        assert_eq!((b[13] as u32, b[14]), (c.sectors_per_cluster, 32));
    }
    let _ = std::fs::remove_dir_all(&dir);
}
