// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// CARDSTRAIGHT (LEDGER SR2228): what is asked of a device, on texts, on a tree like sysfs, and on this machine's own disk, which is
// only asked about and never opened.
use super::*;
use amber_core::block::MemBlock;

fn dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("device-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn what_is_mounted_or_swapped_to_is_in_use() {
    let parts: BTreeSet<Number> = [(8, 16), (8, 17), (254, 3)].into();
    let number = |p: &str| match p {
        "/dev/sdb1" => Some((8, 17)),
        "/dev/sda2" => Some((8, 2)),
        _ => None,
    };
    let ask = |mounts: &str, swaps: &str| in_use(&parts, mounts, swaps, &number);
    let free = "22 28 0:21 / /proc rw,relatime - proc proc rw\n30 1 8:2 / / rw shared:1 - ext4 /dev/sda2 rw\n31 1 8:1 / /boot rw - vfat /dev/sda1 rw\n";
    let swaps = "Filename\t\t\tType\t\tSize\n/dev/sda2 partition 100\n";
    assert_eq!(ask(free, swaps), Ok(()));
    let says = |l: &str, why: &str| assert!(ask(&format!("{free}{l}\n"), "").unwrap_err().contains(why), "{l}");
    says("40 1 8:16 / /mnt/whole rw - vfat /dev/sdb rw", "mounted at /mnt/whole");
    says("40 1 8:17 / /media/my\\040stick rw,nosuid shared:7 master:1 - vfat /dev/sdb1 rw", "mounted at /media/my stick");
    says("40 1 254:3 / /secret rw - ext4 /dev/mapper/x rw", "/secret");
    // btrfs mounts under a number that is no device's.
    says("40 1 0:44 /sub /home rw shared:9 - btrfs /dev/sdb1 rw,subvol=/sub", "/home");
    // What cannot be read is no yes.
    says("40 1 what / /x", "does not parse");
    says("40 1 8:99999999999 / /x rw - a b c", "does not parse");
    assert!(ask(free, "Filename\n/dev/sdb1 partition 5\n").unwrap_err().contains("swap"));
}

#[cfg(unix)]
#[test]
fn a_disk_is_asked_with_its_parts_and_what_stands_on_them() {
    use std::os::unix::fs::symlink;
    let d = dir("sys");
    let put = |p: &str, t: &str| {
        let f = d.join(p);
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, t).unwrap();
    };
    put("devices/sdb/dev", "8:16\n");
    put("devices/sdb/queue/x", "");
    put("devices/sdb/sdb1/dev", "8:17\n");
    put("devices/sdb/sdb1/partition", "1\n");
    put("devices/sdb/sdb2/dev", "8:18\n");
    put("devices/sdb/sdb2/partition", "2\n");
    put("devices/dm-3/dev", "254:3\n");
    put("devices/dm-4/dev", "254:4\n");
    for p in ["dev/block", "devices/sdb/sdb2/holders", "devices/dm-3/holders"] {
        fs::create_dir_all(d.join(p)).unwrap();
    }
    symlink("../../devices/sdb", d.join("dev/block/8:16")).unwrap();
    symlink("../../devices/sdb/sdb1", d.join("dev/block/8:17")).unwrap();
    // An unlocked volume on the second partition, and another on that.
    symlink("../../../dm-3", d.join("devices/sdb/sdb2/holders/dm-3")).unwrap();
    symlink("../../dm-4", d.join("devices/dm-3/holders/dm-4")).unwrap();
    assert_eq!(with_its_parts(&d, (8, 16)).unwrap(), [(8, 16), (8, 17), (8, 18), (254, 3), (254, 4)].into());
    assert!(with_its_parts(&d, (8, 17)).unwrap_err().contains("it is a partition"));
    assert!(with_its_parts(&d, (9, 0)).unwrap_err().contains("does not say what stands on it"));
    fs::remove_dir_all(&d).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn numbers_are_unpacked_as_linux_packs_them() {
    for (d, n) in [(0x0810, (8, 16)), (0xFE03, (254, 3)), (0x0001_0310_3001_2334, (0x10123, 0x3103_0034)), (0x0000_A000_1234_5678, (0xA456, 0x1_2378))] {
        assert_eq!(split(d), n, "{d:#x}");
    }
}

/// The disk that holds this machine's root is found to be in use. It is asked about and not opened.
#[cfg(target_os = "linux")]
#[test]
fn this_machines_own_disk_is_refused() {
    use std::os::unix::fs::MetadataExt;
    assert!(free(Path::new("/dev/null")).unwrap_err().contains("it is no disk"));
    let root = split(fs::metadata("/").unwrap().dev());
    let Ok(sys) = fs::canonicalize(format!("/sys/dev/block/{}:{}", root.0, root.1)) else { return crate::test_fetch::skipped("the root file system here is on no block device") };
    let sys = if sys.join("partition").exists() { sys.parent().unwrap().to_path_buf() } else { sys };
    let node = Path::new("/dev").join(sys.file_name().unwrap());
    if !node.exists() {
        return crate::test_fetch::skipped("no node of the root disk here");
    }
    let e = free(&node).unwrap_err();
    assert!(e.contains("is mounted at /"), "{}: {e}", node.display());
    // Nobody can tell where the list is not there: no, and never "not mounted".
    let e = free_by(&node, "/nonexistent/mountinfo").unwrap_err();
    assert!(e.contains("cannot tell whether it is mounted (/nonexistent/mountinfo"), "{e}");
}

#[test]
fn what_a_disk_holds_is_told_apart() {
    let n = 8192usize;
    let ask = |b: Vec<u8>| holds(&mut MemBlock::from_bytes(b)).unwrap();
    let foreign = |b: Vec<u8>, what: &str| match ask(b) {
        Holds::Foreign(w) => assert!(w.contains(what), "{what}: {w}"),
        h => panic!("{what}: {h:?}"),
    };
    let zeros = vec![0u8; n * 512];
    assert_eq!(ask(zeros.clone()), Holds::Nothing);
    assert_eq!(ask(vec![0xFF; n * 512]), Holds::Nothing);
    assert_eq!(ask(vec![0u8; 512]), Holds::Nothing);
    let with = |at: usize, d: &[u8]| {
        let mut b = zeros.clone();
        b[at..at + d.len()].copy_from_slice(d);
        b
    };
    foreign(with(0, &[1]), "data, and no partition table");
    foreign(with((n - 1) * 512 + 511, &[1]), "data, and no partition table");
    foreign(with(510, &[0x55, 0xAA]), "MBR partition table, or a file system");
    // One end 0 and the other 0xFF is neither.
    foreign([vec![0; n * 256], vec![0xFF; n * 256]].concat(), "data");
    foreign(with(512, b"EFI PART"), "a GPT that is damaged");
    foreign(with((n - 1) * 512, b"EFI PART"), "a GPT that is damaged");
    foreign(with(4096, b"EFI PART"), "of another sector size");
    let e = gpt::Entry::new([0xAF; 16], [9; 16], 2048, 4095, "family photos");
    let mut b = zeros.clone();
    for (l, d) in gpt::Image::build(n as u64, [7; 16], &[e]).unwrap().writes() {
        b[l as usize * 512..][..d.len()].copy_from_slice(d);
    }
    foreign(b, "a GPT that una-card did not write, with 1 partitions: family photos");
}
