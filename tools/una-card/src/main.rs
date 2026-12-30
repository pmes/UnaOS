// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// una-card — the x86 card image with a UnaFS system volume (UNAFSX86 M3, SH-2 rung 1), now laid by
// `amber_core` (SELFINSTALL2, rmbp-ledger B310). Replaces `unaos/scripts/make-x86-card.py`.
//
//   p1  EFI System Partition  FAT32, holds target/x86_64_esp/ + target/x86_64_data/ (amber_core::fat32_tree, SELFFAT LEDGER SR2163).
//   p2  UnaFS system volume   the bytes `tools/unafs init` produced; found by the kernel by SUPERBLOCK
//                             MAGIC (`locate_unafs`), the type GUID is advisory.
//
// The GPT (protective MBR, both headers, both arrays, CRCs) is `amber_core::Plan::for_image` +
// `Plan::gpt` — byte-for-byte the table the retired script wrote (the core's golden KAT pins it) —
// laid by `amber_core::plan_apply::apply` (AMBER1), the same write list `amber plan` dry-runs.
//
// Usage: una-card --esp DIR --data DIR --unafs IMG -o OUT [--fat-mb N] [--skip NAME]... [--lba 512|4096]
//        [--date SECONDS]
//        [--dry] [--erase-foreign-disk]
//        una-card p2 CARD FILE                  (p2 of a card as a file, for `unafs`, which opens a volume and no card)
//        una-card show IMG                      (print the plan read back off an image)
//        una-card resalt CARD [--dry]
//
// `resalt`, and an OUT that is a device: a written card gets an identity of its own (twins.rs, SELFFAT-TWINS, LEDGER SR2191).
//
// OUT is made as OUT.part, looked at again, and then gets its name. A device is written only if it is a whole disk with nothing
// mounted; one that holds anything but a card of una-card is written only with `--erase-foreign-disk`. `--dry` says what is
// on it and what would be written, and writes nothing (device.rs, CARDSTRAIGHT, LEDGER SR2228).
//
// `--date`: the date of every file on p1, in seconds since 1970, UTC: the commit's (SELFFAT-DATE, LEDGER SR2190; `builder
// commit-time` prints it). Without it they say 1980-01-01, never the clock: the same trees and date give the same card.
//
// ROOTDISK2 (rmbp-ledger B401, R94): `--skip NAME` leaves a top-level entry of either tree off p1 (arroyo passes
// `--skip APPS --skip LIB`: those live on the UnaFS volume, staged by `tools/unafs put`), and p2 is copied SPARSE —
// an all-zero MiB of the UnaFS image is seeked over, not written, so a 4 GiB volume costs the host what it holds.

use std::path::{Path, PathBuf};

fn die(msg: &str) -> ! {
    eprintln!("una-card: {msg}");
    std::process::exit(1);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("show") {
        match args.get(1) {
            Some(p) => return una_card::show(Path::new(p)).unwrap_or_else(|e| die(&e)).iter().for_each(|l| println!("{l}")),
            None => die("usage: una-card show IMG"),
        }
    }
    if args.first().map(String::as_str) == Some("resalt") {
        let (dry, path) = match &args[1..] {
            [p] => (false, p),
            [p, d] if d == "--dry" => (true, p),
            _ => die("usage: una-card resalt CARD [--dry]"),
        };
        return una_card::twins::resalt(Path::new(path), dry).unwrap_or_else(|e| die(&format!("{path}: {e}")));
    }
    if args.first().map(String::as_str) == Some("p2") {
        let [_, card, to] = &args[..] else { die("usage: una-card p2 CARD FILE") };
        return println!("{}", una_card::take_p2(Path::new(card), Path::new(to)).unwrap_or_else(|e| die(&e)));
    }
    let (mut erase_foreign, mut dry) = (false, false);
    let (mut esp, mut data, mut unafs, mut out, mut fat_mb, mut lba) = (None, None, None, None, 0u64, 512usize);
    let mut date = None;
    let mut skip: Vec<String> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().cloned().unwrap_or_else(|| die(&format!("{a} needs a value")));
        match a.as_str() {
            "--esp" => esp = Some(PathBuf::from(val())),
            "--data" => data = Some(PathBuf::from(val())),
            "--unafs" => unafs = Some(PathBuf::from(val())),
            "-o" | "--out" => out = Some(PathBuf::from(val())),
            "--fat-mb" => fat_mb = val().parse().unwrap_or_else(|_| die("--fat-mb takes a number")),
            "--dry" => dry = true,
            una_card::device::ERASE => erase_foreign = true,
            "--skip" => skip.push(val()),
            "--date" => date = Some(val().parse::<u64>().unwrap_or_else(|_| die("--date takes seconds since 1970"))),
            "--lba" => lba = val().parse().ok().filter(|l| amber_core::gpt::lba_ratio(*l).is_ok()).unwrap_or_else(|| die("--lba takes 512, 1024, 2048 or 4096")), // NVME4KN-FIXTURE (Z40)
            _ => die("usage: una-card --esp DIR --data DIR --unafs IMG -o OUT [--fat-mb N] [--skip NAME]... [--lba 512|4096] [--date SECONDS] [--dry] [--erase-foreign-disk] | una-card p2 CARD FILE | una-card show IMG | una-card resalt CARD [--dry]"),
        }
    }
    let (Some(esp), Some(data), Some(unafs), Some(out)) = (esp, data, unafs, out) else {
        die("usage: una-card --esp DIR --data DIR --unafs IMG -o OUT [--fat-mb N] [--skip NAME]... [--lba 512|4096] [--date SECONDS] [--dry] [--erase-foreign-disk]");
    };
    let order = una_card::Order { trees: &[esp, data], p2: una_card::P2::File(&unafs), out: &out, fat_mb, skip: &skip, date, lba, erase_foreign, dry };
    una_card::make(order).unwrap_or_else(|e| die(&e)).iter().for_each(|l| println!("{l}"));
}
