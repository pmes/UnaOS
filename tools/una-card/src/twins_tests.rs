// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFFAT-TWINS (LEDGER SR2191): the draw, `resalt` on an image file, and the way a used device is written. No device is
// attached and none is looked for: a file filled with 0xFF stands for one.
use super::*;
use amber_core::block::{MemBlock, Window};
use amber_core::fat32_format::FormatParams;
use amber_core::fat32_host::HostTree;
use amber_core::plan::{PartKind, PartReq, Plan, Size};
use std::path::PathBuf;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("twins-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("esp/EFI/BOOT")).unwrap();
    std::fs::write(d.join("esp/EFI/BOOT/BOOTX64.EFI"), b"loader").unwrap();
    let mut p2 = vec![0u8; 3 << 20];
    p2[..5].copy_from_slice(b"UNAFS");
    std::fs::write(d.join("p2"), p2).unwrap();
    d
}

fn lay(d: &Path, out: &Path, device: bool, lba: usize) -> io::Result<Plan> {
    let parts = [
        PartReq { kind: PartKind::Esp, size: Size::Sectors(80 * 2048), name: "UNAOS-ESP", seed: b"a" },
        PartReq { kind: PartKind::UnaFS, size: Size::Sectors(3 * 2048), name: "UNAOS-UNAFS", seed: b"b" },
    ];
    let plan = Plan::for_image(b"UNAOS-X86-CARD", &parts).unwrap();
    let mut files = HostTree::new();
    files.add_folder(&d.join("esp"), &|_| false).unwrap();
    let placed = files.plan(80 * 2048, &FormatParams { sectors_per_cluster: None, ..FormatParams::installer_esp(2048) }).unwrap();
    if !device {
        File::create(out)?.set_len(plan.disk_sectors * 512)?;
    }
    crate::lay(open(out)?, &plan, lba, &d.join("p2"), &files, &placed, !device).map(|_| plan)
}

#[test]
fn a_used_device_keeps_nothing_of_the_old_inside_the_card() {
    let d = dir("used");
    let (file, dev) = (d.join("file"), d.join("dev"));
    for lba in [512, 4096] {
        let plan = lay(&d, &file, false, lba).unwrap();
        let size = plan.disk_sectors as usize * 512;
        std::fs::write(&dev, vec![0xFFu8; size + 5 * 512]).unwrap();
        lay(&d, &dev, true, lba).unwrap();
        let (f, v) = (std::fs::read(&file).unwrap(), std::fs::read(&dev).unwrap());
        assert!(v[size..].iter().all(|&b| b == 0xFF), "written past the card");
        let p2 = plan.parts[1].first as usize * 512;
        assert!(v[..2048 * 512] == f[..2048 * 512] && v[p2..size] == f[p2..], "lba {lba}");
        let mut blk = MemBlock::from_bytes(v);
        amber_core::fat32_check::check(&mut Window::new(&mut blk, 2048, 80 * 2048).unwrap()).unwrap();
    }
    std::fs::write(&dev, vec![0xFFu8; 1 << 20]).unwrap();
    assert!(lay(&d, &dev, true, 512).unwrap_err().to_string().contains("2048 sectors, and the card needs"));
    assert!(std::fs::read(&dev).unwrap().iter().all(|&b| b == 0xFF), "too small, and still written to");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn resalt_of_a_file_says_and_does_the_same() {
    let d = dir("resalt");
    let f = d.join("card.img");
    lay(&d, &f, false, 512).unwrap();
    let before = std::fs::read(&f).unwrap();
    let draw: [u8; DRAW] = core::array::from_fn(|i| (i as u8).wrapping_mul(5).wrapping_add(1));
    let dry = resalt_with(&f, true, &draw).unwrap();
    assert!(std::fs::read(&f).unwrap() == before, "--dry wrote");
    let last = dry.last().unwrap();
    assert!(last.contains("nothing was written") && dry.iter().filter(|l| l.contains("would write sector")).count() == 6, "{dry:?}");
    assert_eq!(dry.iter().filter(|l| l.contains(" -> ")).count(), 9, "eight fields and the last line: {dry:?}");
    let wet = resalt_with(&f, false, &draw).unwrap();
    assert_eq!(wet[..8], dry[..8], "what was shown is what was done");
    let mut blk = MemBlock::from_bytes(before);
    let new = salt::resalt(&mut blk, &draw).unwrap();
    new.write(&mut blk).unwrap();
    assert!(std::fs::read(&f).unwrap() == blk.data);
    assert!(wet.last().unwrap().contains(&format!("serial {:08x} -> {:08x}; written, read back and equal", new.old_serial, new.new_serial)), "{wet:?}");
    let e = resalt_with(&d.join("none"), false, &draw).unwrap_err();
    assert!(e.contains("not opened") && e.contains("the card is untouched"), "{e}");
    let e = resalt_with(&d.join("p2"), false, &draw).unwrap_err();
    assert!(e.contains("not a card of una-card") && e.contains("the card is untouched"), "{e}");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_draw_is_random_or_refused() {
    let d = dir("draw");
    assert_ne!(draw().unwrap(), draw().unwrap());
    let none = |_: &mut [u8]| {};
    let some = |b: &mut [u8]| b.iter_mut().enumerate().for_each(|(i, b)| *b = i as u8);
    // The system's bytes first; std's where it has none, too few, or the same one over and over.
    std::fs::write(d.join("good"), (0..200u8).rev().collect::<Vec<_>>()).unwrap();
    assert_eq!(draw_from(&d.join("good"), &some).unwrap()[..3], [199, 198, 197]);
    std::fs::write(d.join("short"), [1, 2, 3]).unwrap();
    std::fs::write(d.join("zero"), [0; 200]).unwrap();
    for f in ["absent", "short", "zero"] {
        assert_eq!(draw_from(&d.join(f), &some).unwrap()[..3], [0, 1, 2], "{f}");
        let e = draw_from(&d.join(f), &|b| b.fill(0)).unwrap_err();
        assert!(e.contains("no identity of its own"), "{f}: {e}");
    }
    assert!(draw_from(&d.join("absent"), &none).is_err());
    assert!(!is_device(&d.join("good")) && !is_device(&d.join("absent")));
    #[cfg(unix)]
    assert!(is_device(Path::new("/dev/null")), "a character device is a device");
    std::fs::remove_dir_all(&d).unwrap();
}
