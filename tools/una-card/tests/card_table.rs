// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// AMBER1 (SR34): the card `una-card` actually writes carries, byte for byte, the table the
// `amber plan` dry run lists for the card plan (`amber_core::plan_apply::writes` of
// `kat::golden_card_plan`) — run end to end through the real binary (a zero 64 MiB UnaFS image for p2).
// SELFFAT (LEDGER SR2163): p1 is judged by `amber_core::fat32_check`, its files byte for byte, and by dosfstools' fsck.fat
// where it is installed.
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use amber_core::block::MemBlock;
use amber_core::fat32_check;

/// p1 of a card, judged, and its files.
fn esp_files(card: &[u8]) -> (amber_core::fat32_check::Checked, BTreeMap<String, Vec<u8>>) {
    let mut blk = MemBlock::from_bytes(card[P1 * 512..(P1 + 128 * 2048) * 512].to_vec());
    let c = fat32_check::check(&mut blk).unwrap_or_else(|e| panic!("p1: {e}"));
    let mut files = BTreeMap::new();
    for f in &c.files {
        let mut d = Vec::new();
        c.read(&mut blk, f, &mut |b| d.extend_from_slice(b)).unwrap();
        files.insert(f.path.clone(), d);
    }
    (c, files)
}

const P1: usize = 2048;

fn una_card(args: &[&str]) -> Output {
    // An empty PATH: no other program can be started.
    Command::new(env!("CARGO_BIN_EXE_una-card")).env("PATH", "").args(args).output().unwrap()
}

#[test]
fn una_card_table_is_the_dry_run() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("una_card_table");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("esp/EFI/BOOT")).unwrap();
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::write(dir.join("esp/EFI/BOOT/BOOTX64.EFI"), b"not a real loader").unwrap();
    File::create(dir.join("unafs.img")).unwrap().set_len(64 << 20).unwrap();
    let out = dir.join("card.img");
    let st = Command::new(env!("CARGO_BIN_EXE_una-card"))
        .env("PATH", "")
        .args(["--esp", dir.join("esp").to_str().unwrap(), "--data", dir.join("data").to_str().unwrap()])
        .args(["--unafs", dir.join("unafs.img").to_str().unwrap(), "-o", out.to_str().unwrap(), "--fat-mb", "128"])
        .output()
        .unwrap();
    assert!(st.status.success(), "una-card failed: {}", String::from_utf8_lossy(&st.stderr));
    let card = fs::read(&out).unwrap();
    let plan = amber_core::kat::golden_card_plan();
    assert_eq!(card.len() as u64, plan.disk_sectors * 512, "card size is the plan's");
    let ws = amber_core::plan_apply::writes(&plan).unwrap();
    for w in &ws {
        let o = w.lba as usize * 512;
        assert_eq!(&card[o..o + w.data.len()], &w.data[..], "{} at lba {} differs from the dry run", w.what, w.lba);
    }
    // Between the arrays and p1, and between p2 and the backup array: untouched zeros.
    assert!(card[34 * 512..2048 * 512].iter().all(|&b| b == 0));
    let (c, files) = esp_files(&card);
    assert_eq!(files, BTreeMap::from([("EFI/BOOT/BOOTX64.EFI".to_string(), b"not a real loader".to_vec())]));
    assert_eq!(c.hidden, 2048, "BPB_HiddSec is p1's first sector");
    let mut blk = amber_core::block::MemBlock::from_bytes(card);
    let rep = amber_core::verify::verify(&mut blk);
    assert!(rep.ok() && rep.matches_plan(&plan).is_ok(), "{:?}", rep.lines());
    let _ = fs::remove_dir_all(&dir);
}

// NVME4KN-FIXTURE (zenbook-ledger Z40): `--lba 4096` lays the same card at 4 KiB LBAs — the header at byte 4096,
// the array at byte 8192, the extents in 4 KiB LBAs (the golden plan / 8), offsets checked BY HAND; p2's bytes
// land at the same byte offset as on the 512 card.
#[test]
fn una_card_4kn_table_offsets() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("una_card_4kn");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("esp/EFI/BOOT")).unwrap();
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::write(dir.join("esp/EFI/BOOT/BOOTX64.EFI"), b"not a real loader").unwrap();
    let mut ufs = vec![0u8; 64 << 20];
    ufs[0..8].copy_from_slice(b"UNAFSTST");
    fs::write(dir.join("unafs.img"), &ufs).unwrap();
    let out = dir.join("card.img");
    let st = Command::new(env!("CARGO_BIN_EXE_una-card"))
        .env("PATH", "")
        .args(["--esp", dir.join("esp").to_str().unwrap(), "--data", dir.join("data").to_str().unwrap()])
        .args(["--unafs", dir.join("unafs.img").to_str().unwrap(), "-o", out.to_str().unwrap(), "--fat-mb", "128", "--lba", "4096"])
        .output()
        .unwrap();
    assert!(st.status.success(), "una-card failed: {}", String::from_utf8_lossy(&st.stderr));
    assert!(String::from_utf8_lossy(&st.stdout).contains(":: X86-CARD: lba=4096 p1 lba=256 p2 lba=33024 total_lbas=49664 "));
    let card = fs::read(&out).unwrap();
    let total = 49_664u64;
    assert_eq!(card.len() as u64, total * 4096, "same bytes as the 512 card");
    let u64at = |o: usize| u64::from_le_bytes(card[o..o + 8].try_into().unwrap());
    assert_eq!(&card[510..512], &[0x55, 0xAA]);
    assert_eq!(card[450], 0xEE);
    assert!(card[512..4096].iter().all(|&b| b == 0), "no 512 B header");
    assert_eq!(&card[4096..4104], b"EFI PART");
    assert_eq!((u64at(4096 + 24), u64at(4096 + 32)), (1, total - 1));
    assert_eq!((u64at(4096 + 40), u64at(4096 + 48), u64at(4096 + 72)), (6, total - 6, 2));
    assert_eq!(&card[8192..8208], &amber_core::gpt::ESP_TYPE);
    assert_eq!((u64at(8192 + 32), u64at(8192 + 40)), (256, 33_023));
    assert_eq!(&card[8320..8336], &amber_core::gpt::UNAFS_TYPE);
    assert_eq!((u64at(8320 + 32), u64at(8320 + 40)), (33_024, 49_407));
    let bh = (total - 1) as usize * 4096;
    assert_eq!(&card[bh..bh + 8], b"EFI PART");
    assert_eq!(u64at(bh + 72), total - 5);
    // p2's first bytes at 4 KiB LBA 33 024 = 512 B sector 264 192: the volume did not move.
    assert_eq!(&card[33_024 * 4096..33_024 * 4096 + 8], b"UNAFSTST");
    assert_eq!(esp_files(&card).1.len(), 1);
    let _ = fs::remove_dir_all(&dir);
}

/// Both trees on p1, one over the other, what is skipped left out; the same card from the same trees; and a tree that does
/// not fit refused with no card left behind.
#[test]
fn both_trees_are_on_p1_and_the_card_repeats() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("una_card_trees-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let put = |p: &str, d: &[u8]| {
        fs::create_dir_all(dir.join(p).parent().unwrap()).unwrap();
        fs::write(dir.join(p), d).unwrap();
    };
    let big: Vec<u8> = (0..5_000_000u32).map(|i| (i ^ (i >> 11)) as u8).collect();
    put("esp/EFI/BOOT/BOOTX64.EFI", b"loader");
    put("esp/kernel.elf", &big);
    put("esp/SRC.SHA", b"");
    put("data/efi/boot/bootlist.txt", b"list");
    put("data/README long name.txt", b"from data");
    put("data/._kernel.elf", b"macOS leaves these");
    put("data/APPS/X.ELF", b"on p2");
    put("data/lib/y", b"on p2");
    File::create(dir.join("unafs.img")).unwrap().set_len(1 << 20).unwrap();
    let p = |s: &str| dir.join(s).to_str().unwrap().to_string();
    let card = |out: &str, mb: &str| {
        una_card(&["--esp", &p("esp"), "--data", &p("data"), "--unafs", &p("unafs.img"), "-o", &p(out), "--fat-mb", mb, "--skip", "apps", "--skip", "LIB"])
    };
    let o = card("one.img", "128");
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let one = fs::read(dir.join("one.img")).unwrap();
    let (_, files) = esp_files(&one);
    let want = [("EFI/BOOT/BOOTX64.EFI", &b"loader"[..]), ("EFI/BOOT/bootlist.txt", b"list"), ("README long name.txt", b"from data"), ("SRC.SHA", b""), ("kernel.elf", &big)];
    assert!(files == want.into_iter().map(|(n, d)| (n.to_string(), d.to_vec())).collect(), "{:?}", files.keys());

    std::thread::sleep(std::time::Duration::from_millis(2100)); // past FAT's two-second clock
    assert!(card("two.img", "128").status.success());
    assert!(one == fs::read(dir.join("two.img")).unwrap(), "the same trees gave another card");
    judge_with_fsck(&dir, &one);

    // The commit's date, and what it moves: bytes of p1's folders, and nothing of the serial or the table.
    let dated = |out: &str, date: &str| {
        let o = una_card(&["--esp", &p("esp"), "--data", &p("data"), "--unafs", &p("unafs.img"), "-o", &p(out), "--fat-mb", "128", "--skip", "apps", "--skip", "LIB", "--date", date]);
        (o.status.success(), String::from_utf8_lossy(&o.stderr).into_owned(), fs::read(dir.join(out)).unwrap_or_default())
    };
    let (a, b) = (dated("a.img", "1798642625").2, dated("b.img", "1798642625").2);
    assert!(a == b && a.len() == one.len());
    let moved: Vec<usize> = (0..a.len()).filter(|&i| a[i] != one[i]).collect();
    assert!(!moved.is_empty() && moved.iter().all(|&i| matches!(i % 32, 14..=19 | 22..=25)), "{moved:?}");
    assert_eq!(esp_files(&a).0.volume_id, esp_files(&one).0.volume_id);
    // A card file and two sticks written with dd: `resalt` tells them apart, each time anew, and starts no program.
    let serials: Vec<u32> = ["a.img", "b.img"].iter().map(|f| {
        let o = una_card(&["resalt", &p(f)]);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        esp_files(&fs::read(dir.join(f)).unwrap()).0.volume_id
    }).collect();
    assert!(serials[0] != serials[1] && !serials.contains(&esp_files(&a).0.volume_id), "{serials:x?}");
    assert!(!una_card(&["resalt", &p("esp/kernel.elf")]).status.success() && fs::read(dir.join("esp/kernel.elf")).unwrap() == big);
    // A device that cannot hold the card is refused and is still there. The link keeps a wrong una-card off /dev/null itself.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("/dev/null", dir.join("device")).unwrap();
        let (ok, said, _) = dated("device", "1");
        assert!(!ok && said.contains("0 sectors, and the card needs") && said.contains("no whole card"), "{said}");
        assert!(dir.join("device").is_symlink(), "una-card removed the device");
    }
    let (ok, said, _) = dated("c.img", "yesterday");
    assert!(!ok && said.contains("seconds since 1970"), "{said}");

    File::create(dir.join("esp/huge.bin")).unwrap().set_len(40 << 20).unwrap();
    let o = card("three.img", "40");
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("too small"), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(!dir.join("three.img").exists());
    let left: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| n.contains("tmp")).collect();
    assert!(left.is_empty(), "{left:?}");
    let _ = fs::remove_dir_all(&dir);
}

fn judge_with_fsck(dir: &Path, card: &[u8]) {
    let Some(fsck) = ["/usr/sbin", "/sbin", "/usr/bin", "/usr/local/sbin", "/opt/homebrew/sbin"].iter().map(|d| Path::new(d).join("fsck.fat")).find(|p| p.is_file()) else {
        return; // the native judge has read it; `dosfstools_and_mtools_read_the_volume` in amber_core says NOT RUN by name
    };
    fs::write(dir.join("p1.img"), &card[P1 * 512..(P1 + 128 * 2048) * 512]).unwrap();
    let o = Command::new(fsck).args(["-n", "-v"]).arg(dir.join("p1.img")).output().unwrap();
    let t = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(o.status.success() && !t.contains("differ") && !t.contains("wrong"), "{t}");
}
