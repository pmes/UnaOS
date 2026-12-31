// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFFAT-TWINS (LEDGER SR2191): two cards of one build differ in the fields that name them and in no other byte; what is
// no card of ours is refused; and a write that stops says where.
use std::path::{Path, PathBuf};
use std::process::Command;

use amber_core::block::{Block, BlockError, MemBlock, Window};
use amber_core::crc32;
use amber_core::fat32_check;
use amber_core::fat32_format::FormatParams;
use amber_core::fat32_tree::Tree;
use amber_core::gpt;
use amber_core::plan::{PartKind, PartReq, Plan, Size};
use amber_core::salt::{self, DRAW, resalt, serial};
use amber_core::verify::verify;

#[path = "../../../test_fetch.rs"]
mod test_fetch;
mod beside;

fn draw(seed: u8) -> [u8; DRAW] {
    core::array::from_fn(|i| (i as u8).wrapping_mul(37).wrapping_add(seed).rotate_left(3) ^ seed)
}

fn plan() -> Plan {
    Plan::for_image(
        b"UNAOS-X86-CARD",
        &[
            PartReq { kind: PartKind::Esp, size: Size::Sectors(80 * 2048), name: "UNAOS-ESP", seed: b"UNAOS-X86-ESP" },
            PartReq { kind: PartKind::UnaFS, size: Size::Sectors(2 * 2048), name: "UNAOS-UNAFS", seed: b"UNAOS-X86-UFS" },
        ],
    )
    .unwrap()
}

/// A card with two files, laid as una-card lays it: unsalted, or with a draw.
fn card(draw: Option<&[u8; DRAW]>) -> Vec<u8> {
    let (mut plan, mut tree) = (plan(), Tree::new());
    if let Some(d) = draw {
        salt::plan(&mut plan, d);
        tree.salt(salt::fat(d));
    }
    tree.file("kernel.elf", 70_000, 7).unwrap();
    tree.file("EFI/BOOT/BOOTX64.EFI", 9, 9).unwrap();
    let mut dev = MemBlock::new(plan.disk_sectors);
    amber_core::plan_apply::apply(&plan, &mut dev, amber_core::plan_apply::Mode::Write).unwrap();
    let p1 = &plan.parts[0];
    let mut esp = Window::new(&mut dev, p1.first, p1.sectors()).unwrap();
    let params = FormatParams { sectors_per_cluster: None, ..FormatParams::installer_esp(p1.first) };
    let lay = tree.plan(p1.sectors(), &params).unwrap().write(&mut esp, &mut |id, _, b| {
        b.fill(id as u8);
        true
    });
    lay.unwrap();
    dev.data
}

fn resalted(card: &[u8], d: &[u8; DRAW]) -> Vec<u8> {
    let mut dev = MemBlock::from_bytes(card.to_vec());
    let r = resalt(&mut dev, d).unwrap();
    assert!(dev.data == card, "resalt itself writes nothing");
    r.write(&mut dev).unwrap();
    dev.data
}

fn serial_of(card: &[u8]) -> u32 {
    u32::from_le_bytes(card[2048 * 512 + 67..][..4].try_into().unwrap())
}

/// Every field that may move: the FAT serial twice, then header and entries, primary and backup.
fn fields(total: usize) -> Vec<(&'static str, usize, usize)> {
    let mut v = vec![("serial", 2048 * 512 + 67, 4), ("serial's copy", 2054 * 512 + 67, 4)];
    for (header, array) in [(512, 1024), ((total - 1) * 512, (total - 33) * 512)] {
        v.extend([("header CRC", header + 16, 4), ("disk GUID", header + 56, 16), ("entries CRC", header + 88, 4), ("p1 GUID", array + 16, 16), ("p2 GUID", array + 128 + 16, 16)]);
    }
    v
}

#[test]
fn two_cards_of_one_build_differ_in_their_names_and_nowhere_else() {
    let plain = card(None);
    assert!(plain == card(None), "a file is a function of its content");
    let total = plain.len() / 512;
    for (what, a, b) in [
        ("two salted writes", card(Some(&draw(1))), card(Some(&draw(2)))),
        ("a file and a salted write", plain.clone(), card(Some(&draw(1)))),
        ("a file and itself resalted", plain.clone(), resalted(&plain, &draw(3))),
    ] {
        let fields = fields(total);
        assert_eq!(fields.iter().map(|f| f.2).sum::<usize>(), 8 + 2 * (16 + 2 * 16 + 2 * 4));
        for (name, at, n) in &fields {
            assert!(a[*at..at + n] != b[*at..at + n], "{what}: {name} at {at} is the same");
        }
        let stray: Vec<usize> = (0..a.len()).filter(|&i| a[i] != b[i] && !fields.iter().any(|(_, at, n)| (*at..at + n).contains(&i))).collect();
        assert!(stray.is_empty(), "{what}: bytes {stray:?} differ too");
    }
    // One rule: laid salted, or laid plain and salted after, is the same card to the byte.
    assert!(resalted(&plain, &draw(1)) == card(Some(&draw(1))));
}

#[test]
fn a_salted_card_is_judged_whole() {
    let c = card(Some(&draw(5)));
    let again = resalted(&c, &draw(6));
    assert!(![serial_of(&card(None)), serial_of(&c)].contains(&serial_of(&again)), "a second resalt gives a third serial");
    for c in [c, again] {
        let mut dev = MemBlock::from_bytes(c.clone());
        let rep = verify(&mut dev);
        assert!(rep.ok() && rep.worst() == amber_core::verify::Level::Pass, "{:?}", rep.lines());
        let types: Vec<_> = rep.entries.iter().map(|(_, e)| e.type_guid).collect();
        assert_eq!(types, [gpt::ESP_TYPE, gpt::UNAFS_TYPE], "the types never move");
        let h = rep.primary.unwrap();
        for g in [h.disk_guid, rep.entries[0].1.unique_guid, rep.entries[1].1.unique_guid] {
            let text = gpt::guid_string(&g).to_ascii_uppercase();
            assert!(text.as_bytes()[14] == b'4' && matches!(text.as_bytes()[19], b'8' | b'9' | b'A' | b'B'), "{text} is no version 4 GUID");
        }
        let mut esp = Window::new(&mut dev, 2048, 80 * 2048).unwrap();
        let f = fat32_check::check(&mut esp).unwrap();
        assert_eq!((f.volume_id, f.files.len()), (serial_of(&c), 2));
    }
}

/// The one salt that brings the CRC to 0, found by running the CRC backwards.
#[test]
fn a_serial_is_never_zero() {
    let old = 0x1234_5678u32;
    let mut x = u32::MAX;
    for _ in 0..32 {
        x = if x >> 31 == 1 { (x ^ 0xEDB8_8320) << 1 | 1 } else { x << 1 };
    }
    let salt = (!crc32(&old.to_le_bytes()) ^ x).to_le_bytes();
    let mut both = old.to_le_bytes().to_vec();
    both.extend(salt);
    assert_eq!((crc32(&both), serial(old, salt)), (0, 1));
    assert_eq!(serial(0xCBF4_3926, *b"\x01\x02\x03\x04"), crc32(b"\x26\x39\xF4\xCB\x01\x02\x03\x04"));
    // A draw that gives back the serial the card has is refused, not written.
    let mut c = card(None);
    for at in [2048, 2054] {
        c[at * 512 + 67..][..4].copy_from_slice(&1u32.to_le_bytes());
    }
    let zero = (!crc32(&1u32.to_le_bytes()) ^ x).to_le_bytes();
    let mut d = draw(1);
    d[..4].copy_from_slice(&zero);
    assert!(resalt(&mut MemBlock::from_bytes(c), &d).unwrap_err().contains("draw again"));
}

#[test]
fn what_is_no_card_of_ours_is_refused() {
    let good = card(None);
    let (total, p1) = (good.len() / 512, 2048 * 512);
    let refuse = |c: Vec<u8>, why: &str| {
        let mut dev = MemBlock::from_bytes(c);
        let e = resalt(&mut dev, &draw(1)).err().unwrap_or_else(|| panic!("{why}: let through"));
        assert!(e.contains(why), "{why:?} expected: {e}");
    };
    let with = |at: usize, v: &[u8]| {
        let mut c = good.clone();
        c[at..at + v.len()].copy_from_slice(v);
        c
    };
    // Both boot sectors changed alike, so that it is the field that is refused.
    let boot = |at: usize, v: &[u8]| {
        let mut c = with(p1 + at, v);
        c[p1 + 6 * 512 + at..][..v.len()].copy_from_slice(v);
        c
    };
    refuse(vec![0; 512], "cannot be read");
    refuse(vec![0; 1 << 20], "primary GPT header");
    refuse(with(512 + 60, b"x"), "primary GPT header");
    refuse(with(1024 + 60, b"x"), "GPT entries");
    refuse(with(100, b"boot code"), "sector 0 of its GPT");
    refuse(with((total - 33) * 512 + 20, b"x"), "sector ");
    refuse(with((total - 1) * 512 + 60, b"x"), "sector ");
    refuse(good[..good.len() - 512].to_vec(), "cannot be read");
    refuse(good[..3000 * 512].to_vec(), "cannot be read");
    refuse(boot(3, b"MSDOS5.0"), "OEM name");
    refuse(boot(71, b"NO NAME    "), "not labelled");
    refuse(boot(82, b"FAT16   "), "no FAT32 volume");
    refuse(boot(510, b"\0"), "no FAT32 volume");
    refuse(boot(28, &[1, 0, 0, 0]), "another place");
    refuse(boot(32, &[1, 0, 0, 0]), "another place");
    refuse(boot(67, &[0; 4]), "no serial");
    refuse(with(p1 + 67, b"x"), "backup boot sector");
    refuse(with(p1 + 6 * 512 + 200, b"x"), "backup boot sector");
    // Good tables that are not the card's: other names, another type, one partition more or less, one of them moved.
    let table = |f: &dyn Fn(&mut Vec<gpt::Entry>)| {
        let (mut c, p) = (good.clone(), plan());
        let mut e = p.entries();
        f(&mut e);
        for (lba, b) in gpt::Image::build(p.disk_sectors, p.disk_guid, &e).unwrap().writes() {
            c[lba as usize * 512..][..b.len()].copy_from_slice(b);
        }
        c
    };
    let e = plan().entries();
    refuse(table(&|e| e[0].name[0] = b'X' as u16), "UNAOS-ESP and UNAOS-UNAFS");
    refuse(table(&|e| e[1].type_guid = gpt::BASIC_DATA_TYPE), "UNAOS-ESP and UNAOS-UNAFS");
    refuse(table(&|e| e.truncate(1)), "UNAOS-ESP and UNAOS-UNAFS");
    refuse(
        table(&|v| {
            v[1].last_lba -= 1;
            v.push(gpt::Entry { first_lba: e[1].last_lba, ..e[1] })
        }),
        "UNAOS-ESP and UNAOS-UNAFS",
    );
    refuse(table(&|e| e[0].last_lba -= 1), "another place or size");
}

/// A stick larger than the card, with something else behind it: the same writes, at the card's own end.
#[test]
fn a_larger_device_is_written_only_inside_the_card() {
    let good = card(None);
    let mut large = good.clone();
    large.extend((0..777 * 512).map(|i| i as u8 | 1));
    let new = resalted(&large, &draw(9));
    assert!(new[..good.len()] == resalted(&good, &draw(9))[..] && new[good.len()..] == large[good.len()..]);
}

/// Stops writing after some writes, or says yes and keeps nothing.
struct Failing {
    dev: MemBlock,
    good: usize,
    deaf: bool,
    flush: bool,
}
impl Block for Failing {
    fn sectors(&self) -> u64 {
        self.dev.sectors()
    }
    fn read(&mut self, lba: u64, b: &mut [u8]) -> Result<(), BlockError> {
        self.dev.read(lba, b)
    }
    fn write(&mut self, lba: u64, b: &[u8]) -> Result<(), BlockError> {
        if self.good == 0 {
            return if self.deaf { Ok(()) } else { Err(BlockError::Io) };
        }
        self.good -= 1;
        self.dev.write(lba, b)
    }
    fn flush(&mut self) -> Result<(), BlockError> {
        if self.flush { Ok(()) } else { Err(BlockError::Io) }
    }
}

#[test]
fn a_write_that_stops_says_what_the_card_is() {
    let good = card(None);
    let order = ["backup entries", "backup header", "primary entries", "primary header", "p1's backup boot sector", "p1's boot sector"];
    let run = |good_writes: usize, deaf: bool, flush: bool| {
        let mut dev = Failing { dev: MemBlock::from_bytes(good.clone()), good: good_writes, deaf, flush };
        let r = resalt(&mut dev, &draw(4)).unwrap();
        assert_eq!(r.writes.iter().map(|w| w.what).collect::<Vec<_>>(), order);
        (r.write(&mut dev), dev.dev.data)
    };
    for n in 0..6 {
        let (e, data) = run(n, false, true);
        let e = e.unwrap_err();
        assert!(e.starts_with(order[n]), "{e}");
        let again = resalt(&mut MemBlock::from_bytes(data.clone()), &draw(5));
        match n {
            0 => assert!(data == good && e.contains("image again and then resalt") && e.contains("nothing was written before it"), "{e}"),
            // The table is whole again and p1 is as it was: the card is one that can be resalted.
            4 => assert!(e.contains("p1 still has its old serial: resalt the card again") && again.is_ok(), "{e}"),
            // The advice is needed: a card half written is refused.
            n => assert!(e.contains("image again and then resalt") && e.contains(&format!("new are {}; old are {}", order[..n].join(", "), order[n..].join(", "))) && again.is_err(), "{e}"),
        }
    }
    assert!(run(6, false, true).0.is_ok());
    assert!(run(6, false, false).0.unwrap_err().contains("did not say that it holds it"));
    assert!(run(2, true, true).0.unwrap_err().contains("primary entries reads back differently"));
}

/// `sgdisk -v`, where it is: a judge that is not ours.
#[test]
fn sgdisk_finds_no_fault() {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let Some(sgdisk) = std::env::split_paths(&path).chain(["/usr/sbin", "/sbin"].map(PathBuf::from)).map(|d| d.join("sgdisk")).find(|p| p.is_file()) else {
        return test_fetch::skipped("sgdisk is not installed");
    };
    let f = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("salted-{}.img", std::process::id()));
    std::fs::write(&f, resalted(&card(None), &draw(8))).unwrap();
    let o = Command::new(sgdisk).arg("-v").arg(&f).output().unwrap();
    let t = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    std::fs::remove_file(&f).unwrap();
    assert!(o.status.success() && t.contains("No problems found"), "{t}");
}

/// CARDBESIDE (LEDGER SR2241). A disk has one GUID, and it is not ours to change where others' partitions are; so resalt is for a card
/// that is ours alone, and a disk that is not is refused, wherever our partitions stand on it. The strangers' own table is
/// whole and good: it is refused for what is on it.
#[test]
fn a_disk_with_others_on_it_is_refused_whatever_comes_first() {
    let volume = vec![3u8; 2 << 20];
    for kinds in [&beside::BESIDE_MACOS[..], &beside::OURS_FIRST, &beside::TWO_FATS_OF_OURS, &beside::SECOND_FAT_FIRST] {
        let d = beside::disk(kinds, &volume);
        let mut dev = MemBlock::from_bytes(d.data.clone());
        assert!(verify(&mut dev).ok(), "{kinds:?}: the fixture's table is no good one");
        for (k, e) in &d.parts {
            if !matches!(k, beside::Kind::TheirVolume | beside::Kind::OurVolume) {
                fat32_check::check(&mut Window::new(&mut dev, e.first_lba, e.sectors()).unwrap()).unwrap();
            }
        }
        let e = resalt(&mut dev, &draw(1)).unwrap_err();
        assert!(e.contains("its partitions are not UNAOS-ESP and UNAOS-UNAFS alone"), "{kinds:?}: {e}");
        assert!(dev.data == d.data);
    }
    // Ours alone, by the same hand, in the right order: a card. In the other order it is none that una-card wrote.
    use beside::Kind::{OurEsp, OurVolume};
    assert!(resalt(&mut MemBlock::from_bytes(beside::disk(&[OurEsp, OurVolume], &volume).data), &draw(1)).is_ok());
    assert!(resalt(&mut MemBlock::from_bytes(beside::disk(&[OurVolume, OurEsp], &volume).data), &draw(1)).is_err());
}
