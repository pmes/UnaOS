# CARDCHECK, 2026-12-30: the new FAT32 card writer, judged on a host with the tools and read by our kernel

Writer: `exec-rmbp-selfcard` 4ddd9daaa (detached in exec/selfcard, tree clean). Kernel: 227eb2e6a (exec-join), plus
one read-only fixture, commit ef2b6a4d9 on local branch `exec-cardread` (exec/selfcard-k), not pushed.
No real card, Mac, Jetson or Pi was used. The only firmware that read the layout is OVMF in QEMU.

## 1. Tests
`unshare -rn cargo test --offline -p amber_core -p una-card --no-fail-fast -- --nocapture` (tests.log):
22 passed, 1 failed, 0 ignored, no NOT RUN line. amber_core unit 4/0, fat32_tree 7/1, lba4k 3/0, oracle 5/0; una-card card_table 3/0.

Failed: `dosfstools_and_mtools_read_the_volume` (tests/fat32_tree.rs:350): mcopy: `File "::/café 一😀.txt" not found`.
- Control: a volume made by mkfs.vfat and mcopy fails in the same way for a name with that emoji; `café 一.txt` copies.
  mtools 4.0.49 does not match a name with a character beyond 16 bits. Taken by its short alias, the file's 9 bytes are equal.
- With the emoji taken out of the test's list in a temporary edit (restored), this test passed at 128 and 512 MiB. In that same
  run `short_names_are_the_specs` failed at :120 because of my edit: it shares the list and asks for the emoji file by name.
  In the unmodified run it passed.
- The other seat has to change the test. It is red on a host that has these tools.

## 2. Volumes made by una-card, 71 files
| p1 | cluster | fsck.fat -n -v | summary line |
|---|---|---|---|
| 128 MiB | 512 B | rc=0, no complaint | `p1-128.img: 77 files, 22744/258048 clusters` |
| 512 MiB | 4096 B | rc=0, no complaint | `p1-512.img: 77 files, 2893/130812 clusters` |

mdir rc=0 on both. mcopy -s out rc=0; sha256 of all 71 files and all names equal at both sizes.
fsck.fat -n also rc=0 at 34, 64, 260, 261, 1024, 8192 and 9000 MiB. The same card made twice is byte-equal.
Two bootable cards (real kernel.elf and loader, 160 files), fsck.fat -n rc=0: `174 files, 111753/403218 clusters` (200 MiB),
`174 files, 14075/130812 clusters` (512 MiB).

## 3. What the kernel reads of the changed fields (by reading, unaos/crates/kernel/src)
| field | depends? |
|---|---|
| OEM name, hidden sectors, CHS, boot code | no: parse_bpb (fs/fat.rs:1438 on) reads none; it needs only the EB/E9 jump byte |
| serial | YES: fat.rs:1562, volume_serials :1823, locate_boot_volume :1915 (0 means none), bootloader main.rs:146 (signature 0x29) |
| longer FAT | no: clusters come from the data area (:1491); :1514 only asks that the FAT is big enough |
| FSInfo next-free | no: own hint in memory (:886) |
| files in one run | no: only faster |
| long name for lower case, no case bits | no: match ignores case (:193). Listings now show `kernel.elf`, not `KERNEL.ELF` |
| dates 1980-01-01 | shown as real: is_zero (:167) is true only for an all-zero stamp, so shell.rs:2061 and video/facet.rs:1362 print 1980 |
| `._x`, `.DS_Store` left out | no dependence seen |

Twin serial: the serial is a CRC of the content, so two cards built separately from the same content share it (copies of one image do
so today). With both attached, by reading, `started_from` (fs/bootdisk.rs:3400) answers "Several" and the installer guard refuses. Not run.

## 4. QEMU
Fixture `cardread` (fs/cardread.rs) prints volume_serials and the sha256 of each file as fat.rs reads it. The host compares them with the input.

| boot | card | as | result |
|---|---|---|---|
| run2 | 512 MiB / 128 MiB | USB stick / SATA | 71 of 71 equal on each, unread=0 |
| run3 | 128 MiB / 512 MiB | USB stick / SATA | 71 of 71 equal on each, unread=0 |
| control | 512 MiB by mkfs.vfat+mcopy | USB stick | 71 of 71 equal, names compared without case |
| boot200usb | 200 MiB, booted from | USB, only disk | 160 of 160 equal, unread=0 |
| boot512usb | 512 MiB, booted from | USB, only disk | 160 of 160 equal, unread=0 |
| boot512sata | 512 MiB, booted from | SATA, only disk | booted; cardread did NOT run: it is registered in probe_once, which returns at fat.rs:4236 while no USB/SD disk is present |

Verbatim (serial-run1.log, serial-run2.log):

    FS: FAT mounted: FAT32 vol@LBA2048 volsec=1048576 bps=512 spc=8 nfat=2 fatsz=1024sec reserved=32 fat@LBA2080 data@LBA4128 clusters=130812 rootclus=2
    FS:             15       A Long Mixed-Case Name for the Card.txt
    [cardread] source=global serials=Ok([e06faf26]) first_free=Ok(2895) ...
    [cardread] source=global sha=25529a074ed0c19a103a585995472bf60c4969a6dc3ecec25b840420632b2b2d size=5242892 path=./BIGPAT.BIN
    [cardread] source=global done files=75 folders=6 unread=0
    [cardread] source=ahci1 serials=Ok([3393f234]) first_free=Ok(22750) ...

(75 files: 71 and four that our own LFNTEST fixture writes to the stick. On SATA the one extra file is OVMF's `NvVars`.)

Booted from the card (serial-boot200usb.log): OVMF started it, our loader loaded the kernel, and:

    :: X86BIND: root=global:/kernel.elf serial=0x7e823af2 by=content bootinfo=0x7e823af2 agrees=yes mounts=5 layout=true -> PASS ::
    :: KELFHASH: slot=A hash=ok sha=f2dabc7f why=ok bad=0 -> PASS ::

What these runs are not:
- The arroyo lane itself was RED in all four lane runs. In run2, run3 and control the verdict was `truncated`: 3 required witnesses
  never printed, SDHCPOST among them; I had removed the SD card in those three. FAIL lines: VERDICTS, TESTF (I set UNAOS_TESTF=0),
  PREFSBUSY, REMTRASH in all four; USBSTOR in run2, run3 and control. The control's stick is the old kind of volume and gives the
  same FAIL lines, but its SATA disk is a new card, and there is no run without any new card.
  The direct boots were ended by a timer and have no lane verdict. Only the rows above are claimed.
- After the guest wrote to the stick and was killed, fsck.fat reports a dirty bit and reclaimed clusters: 21 on the new 512 MiB volume,
  21 on the mkfs.vfat control, 90 on the new 128 MiB volume (no control at that size).
- SELFHOST did not check SRC.TGZ: in run1 it looked at the SD card, in the others it ran before the USB disk was up
  ("no program-source volume"). So the srcextract dry run did not run either. cardread's sha of SRC.TGZ is equal to SRC.SHA.

## 5. .src-manifest (by reading, selfhost/extract.rs; no extraction was run)
Kept, as /SRC/.src-manifest. on_header (:170) skips only links and special members (:212), target/ (:221) and unsafe components (:227).
fat_name (:352) leaves the leading dot and the name as they are. create_in_dir (:609) writes it with a long name. Verify counts it.

But: over an existing /SRC, a file whose SIZE equals the member's is left unwritten (extract.rs, begin(), the arm before :609,
"Same size as the member => a finished earlier run"). A .src-manifest of a different build with the same length would stay old, and
so would any source file changed without a length change. The check after extraction re-reads only the last RING members;
.src-manifest is the last, so it would be caught there as a MISMATCH and FAIL; an earlier file would not be caught.
This is ours and older than the new card. Extract into an empty /SRC until it is changed.

The 512 MiB archive limit is unaos/libs/media/pixel_core/src/inflate.rs:79.

## Left behind
Logs, scripts and card images in exec/scratch/selfcard. Branch exec-cardread, one commit. Build output in exec/selfcard and exec/selfcard-k (3 GB).
