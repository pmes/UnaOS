# FIXTURESAFE (SR10275): census of test fixtures that destroy files

93 rows: fixtures that delete, overwrite or reset something by a fixed name. 85 are fixed and 8 are left, each with its reason.

## How it was read

A script found 370 names in the `tests` registry and 683 functions named selftest, witness or fixture, over both
architectures. It followed calls from those to an unlink, remove_dir, put_file, tree delete, Trash empty, snapshot drop,
truncate or rename, which gave 187 file and function pairs. Those pairs were read by hand; the other fixtures were not.
The gate (`unaos/scripts/fixture-unlink-gate.sh`) then found fixtures the script had missed, and they are included.
A row can stand for several legs. Paths are under `unaos/crates/kernel/src/`. Line numbers are from the last code commit.

"Own folder" means `fs/fixture.rs` made it by an exclusive create: a taken name prints `-> SKIP reason=folder-exists`
and nothing is touched. SKIP means the fixture prints a SKIP and leaves the name as it found it.

## Fixed

| Fixture | file:line | What it destroys | Volume | Now |
|---|---|---|---|---|
| TRASH | fs/trash.rs:371 | emptied the Trash three times; unlinked TRASHFX.TXT | home | own folder TRASHFX holds a Trash of its own |
| TRASHRM | fs/trash.rs:312 | emptied the Trash; unlinked QRMFX.TXT, MRMFX.TXT, NOWFX.TXT | home | own folder RMFX; planted-file leg |
| UNAFSTIME | fs/unafstime.rs:113 | unlinked TIMEFX.TXT | home | own folder TIMEFX |
| TRASHTOAST | tests.rs:4698 | deleted the TrashToastTest tree | home | own folder |
| TRASHTOAST empty leg | tests.rs:5511 | emptied the Trash | home | own folder TTEMPTY; purges only its own three items |
| QUARRYOPS | video/quarry/ops.rs:1030 | deleted the QOPSTMP tree; sent a delete of the home, expecting a refusal | home | own folder; the home refusal is asked of the guard |
| UNPLUG | tests.rs:1921 | unlinked UNPLUG.TMP; wrote into it; left NEW.TMP | card under test | own folder UNPLUGFX |
| FATREPLACE and movewin | fs/fat/replace.rs:1861 | put_file, unlink and bent entries at 9 root names; unlinked DST.TXT and SRC.TXT in folders it had not made | boot FAT (`/` or `/boot`) | SKIP when any name exists. Its fault legs cut writes on the volume under test, and every image line carries it: it writes only its own names |
| SELFBUILD1 | arch/x86_64/linuxabi/selfbuild.rs:88 | unlinked and wrote hello.lnx, hellop.lnx | home | own folder SELFBLD1 |
| SELFBUILD2 | arch/x86_64/linuxabi/selfbuild2.rs:112 | wrote over kat2.tmp | home | own folder SELFBLD2 |
| SELFBUILD3 | arch/x86_64/linuxabi/selfbuild3.rs:160 | wrote over kat3.tmp and its output | home | own folder SELFBLD3 |
| SELFBUILD4 | arch/x86_64/linuxabi/selfbuild4.rs:203 | unlinked hello4.lnx; wrote over kat4.tmp | home | own folder SELFBLD4 |
| SELFBUILD5 | arch/x86_64/linuxabi/selfbuild5.rs:140 | unlinked rust2.lnx | home | own folder SELFBLD5 |
| SELFBUILD6 | arch/x86_64/linuxabi/selfbuild6.rs:127 | unlinked hello6.lnx, pm6.lnx | home | own folder SELFBLD6 |
| PLAYWAV, PUMPHDA, SINKALL | drivers/hda_play.rs:416 | wrote over TEST.WAV and unlinked it | home or `/` | own folder PLAYFX |
| APPTRUST | fs/apptrust.rs:372 | wrote over and unlinked its probe objects and /apps/APTCOPY.TMP, APTANON.TMP | `/system`, `/apps` | exclusive creates; removes only what it made |
| OPENERTRUST | fs/assoc.rs:772 | unlinked OTPROBE.TXT, OTCOPY.TXT | `/system` and every writable volume | own folder OTFX on each |
| FILETYPES sticky leg | fs/assoc.rs:642 | unlinked FTPROBE.TXT | `/system` | own folder FTFX |
| ATTRSURF | fs/attrsys.rs:291 | unlinked ATTRSURF.T | home | own folder ATTRFX |
| FILETYPE | fs/filetype.rs:276 | unlinked its case files; left the text/plain default set | home | own folder FTYPEFX; the default is put back |
| SDWRITE | fs/bootdisk.rs:2290 | an existing SDWRITE.TXT was already left alone, reported as FAIL | card root | SKIP name-exists |
| NAMEINDEX | fs/nameindex.rs:104 | unlinked NameIndexKat.txt, nikat-moved.txt | `/var` | SKIP name-exists |
| NAMEINDEXTX | fs/nameindex.rs:226 | emptied the nixtx tree | `/var` | own folder nixtx |
| ROOTACL | fs/rootacl.rs:121 | unlinked .rootacl-scratch, .rootacl-anon | `/system/types` | SKIP name-exists |
| MACHINESTORE | fs/rootacl.rs:214 | anon write probe aimed at the `general` store; unlinked its probe names | `/settings` | probe aims at its own file; SKIP name-exists |
| K4-write | fs/unafs.rs:1695 | unlinked K4TEST.TXT | native root | SKIP name-exists |
| K8a-cow | fs/unafs.rs:1835 | unlinked K8CUT.TXT | native root | SKIP name-exists |
| K8b-snap | fs/unafs.rs:2012 | dropped EVERY snapshot on the volume; unlinked K8BSNAP.TXT | native root | SKIP when a snapshot or the name exists |
| K8c-snapread | fs/unafs.rs:2245 | dropped EVERY snapshot on the volume; unlinked K8CSNAP.TXT | native root | SKIP when a snapshot or the name exists |
| F2-mutations | fs/unafs.rs:2452 | unlinked F2SRC, F2DST, F2OTHER.TXT | native root | SKIP name-exists |
| UNAFSX86-T | fs/unafs.rs:2742 | wrote over and unlinked unafsx86.tst | `/home` | SKIP name-exists |
| UNAFSLOCK write leg | fs/unafs.rs:4365 | wrote into and unlinked unafslock.tmp | `/var` | SKIP name-exists |
| VFS2-fat | fs/vfs.rs:2449 | unlinked VFS2TST.TXT | boot FAT (`/` or `/boot`) | in /BOOTTEST; SKIP name-exists |
| VFS2-native | fs/vfs.rs:2538 | unlinked vfs2ntv.txt | native root | SKIP name-exists |
| RMDIR-UNAFS | fs/vfs.rs:2903 | emptied and removed RMDIRW | native root | SKIP folder-exists |
| TSTE layout.mv | shell.rs:4268 | unlinked LAYMV1/2/3.TMP | `/boot`, `/apps` | SKIP name-exists |
| LFNMV | shell.rs:8593 | unlinked every LONGNA* file and three more names | `/boot` | in /BOOTTEST; SKIP name-exists; LONGNA* names stay |
| TSTE vfsroute.touch | shell.rs:4628 | removed VFSR1.TXT | `/` | SKIP name-exists |
| TSTE vfsroute.refuse | shell.rs:3674 | sent a remove_dir to VFSROUTE.DIR | `/` | SKIP, naming what the check answered |
| TSTE shell.relics | shell.rs:3374 | wrote over, moved over and removed RELIC1-3.TXT; unlinked XVOL.TXT | `/` and one more volume | SKIP name-exists |
| SELFDIAG | selfdiag.rs:245 | wrote over its tree and left it behind | `/var/tmp` or `/boot` | own folder |
| UNAAPP | unaapp.rs:167 | unlinked and re-laid fix.rs, fix2.txt, moved.txt | `/var/tmp/una` | own folder |
| UNAAPP trash leg | unaapp.rs:239 | unlinked unatrash.txt from the Trash | home | own folder; a taken Trash name answers skip |
| UNAAPP acl leg | unaapp.rs:195 | sent an anon truncating write to UNAPROBE.TXT | `/apps` | a taken name answers skip |
| IMGVIEW | video/facet.rs:2114 | unlinked IVTESTA/B/C.PNG | home | own folder IVTEST |
| FACET raw | video/facet_raw.rs:254 | unlinked RAWTEST*.ARW | home | own folder RAWTEST; reads from RAM when taken |
| PANICSCREEN | video/panicscreen.rs:552 | wrote over and unlinked panic.probe | `/var/log` | exclusive create |
| QUARRYLIVE | video/quarry/livedir.rs:345 | deleted the QLIVETMP tree | home | own folder |
| FILEOPEN | video/quarry/live.rs:4410 | unlinked FILEOPEN.TXT | `/` and home | exclusive creates |
| FILEVERSIONS face | tests.rs:3218 | wrote over and deleted VersionsFace.txt and its versions | home | a taken name answers skip |
| TEXTEDIT | video/textedit.rs:607 | saved over and unlinked TEXTEDIT.TMP | first writable volume | a taken name is passed over |
| WINDOW2 fixed20m | window2.rs:152 | wrote over and unlinked window2-fixed20m.lnx | home | a taken name answers skip |
| HWTAB2 report probe | video/settings.rs:5022 | saved over a hardware report | home | a taken name answers skip |
| DIRNS (aarch64) | arch/aarch64/syscall.rs:25010 | unlinked DIRNS.TXT and the DIRNSD tree | boot FAT (`/` or `/boot`) | in /BOOTTEST; SKIP name-exists |
| DIRNS (x86) | arch/x86_64/syscall.rs:24162 | unlinked the DIRNSD tree | boot FAT (`/` or `/boot`) | in /BOOTTEST; SKIP name-exists |
| UNAFSGROW leg 2 | fs/unafsgrow.rs:35 | unlinked unafsgrow.img, wrote it, left it | `/var/tmp` | a taken name runs the leg in RAM |
| UNINSTALL | install/uninstall.rs:298 | uninstalled an app named uninstfx | `/apps` | SKIP name-exists |
| UNDOMOVE | tests.rs:2196 | deleted the UndoMoveTest tree | home | SKIP folder-exists |
| UNDOKEYS | tests.rs:4796 | deleted the UndoKeysTest tree | home | SKIP folder-exists |
| QUARRYIO | video/quarry/columns.rs:748 | deleted the QIOTMP tree | home | SKIP folder-exists |
| QUARRY2 disk leg | video/quarry/columns.rs:1187 | wrote over and unlinked Q2NOTE.MD | home | a taken name skips the leg |
| DRAGDROP | video/quarry/dragdrop.rs:398 | deleted the DragDropTest tree | home | SKIP folder-exists |
| DRAGDROP2 | video/quarry/dragdrop.rs:613 | deleted the DragDrop2Test tree | home | SKIP folder-exists |
| FATGROW | fs/fat.rs:4958 | emptied and removed FGROWDIR | boot FAT (`/` or `/boot`) | in /BOOTTEST; SKIP folder-exists |
| FAT-LFN, FAT-LFN-DEL, FAT-LFN-MV | fs/fat.rs:6058 | emptied and removed LFNTEST | boot FAT (`/` or `/boot`) | own folder with a marker: the LFNTEST it leaves is taken back by the next boot; any other LFNTEST SKIPs |
| ABIMAGE | install/abimage.rs:497 | dropped a pending staged kernel (STAGE, NEW, SIDECAR, SHUTDOWN) | ESP | SKIP name-exists |
| KELFSTAGE | tests.rs:2508 | dropped a pending staged kernel | ESP | SKIP name-exists |
| HCRON round-trip | fs/holocron.rs:1555 | wrote over and unlinked HCRNTEST.DAT | boot FAT (`/` or `/boot`) `/HCRON` | SKIP name-exists |
| STORM fat writer (`storm n fat`) | shell.rs:6842 | wrote over and deleted STORMW.TMP | USB stick | SKIP name-exists |
| SETTINGSMAP font leg | tests.rs:6413 | left an unset preference stored | preferences | an unset key goes back to unset |
| PREFSCLIENT | prefs_client.rs:453 | left an unset idle minutes stored | preferences | an unset key goes back to unset |
| PREFCHANGED | prefchanged_fx.rs:56 | left an unset idle minutes stored | preferences | an unset key goes back to unset |
| Ring-3 boot battery (aarch64) | arch/aarch64/syscall.rs:16356 | deleted or wrote over about 40 fixed .BIN and .TXT names and FDSUB, FDR0, FMSUB, FMDIR in the root at every boot; grew GROW.BIN | boot FAT (`/` or `/boot`) | own folder /BOOTTEST with a marker (`fs/battery.rs`): its names are looked up there. A folder without the marker SKIPs every leg |
| K2-metal (aarch64, `k2_leave`) | arch/aarch64/syscall.rs:20308 | creates and deletes K2PRIV.BIN | boot FAT (`/` or `/boot`) | the one leg that must act in the root (it tests the boot rebuild of root names across a power cut): runs only with `tests-at-boot`, else SKIP acts-at-fat-root; a K2PRIV.BIN its program does not own SKIPs |
| PLAYER | video/player.rs:835 | wrote over and unlinked PLAYERFX.WAV | home or `/` | player.rs is a guarded file and is unchanged; `tests::call` SKIPs when the name exists, and removes it after a run |
| NLE and its size leg | video/player.rs:2026 | wrote over 26 fixed .MP4, .MKV and .EDL names and left them | home or `/` | as PLAYER: `tests::call` holds the 26 names; the gate compares the table with player.rs |
| UNDOMOVE Trash leg | tests.rs:2196 | deleted any Trash item with a matching name | home | acts only on Trash names that were not there before |
| Ring-3 file chain (x86, `tests ladder`) | arch/x86_64/syscall.rs:30661 | deletes FRESH, DELME, DEFER, GROW, STOR1-3, WRFOR and S9G.BIN | boot FAT (`/` or `/boot`) | own folder /BOOTTEST with a marker, as the aarch64 battery |
| SETTINGSFILES | prefs.rs:1022 | removed settings/sftest | preferences | SKIP name-exists |
| PREFSCAP | prefs.rs:1175 | removed settings/pcaptest | preferences | SKIP name-exists |
| install engine fixture | install/partition.rs:1017 | partitions and formats a scratch disk at boot | a second disk | takes a `census::TestLane`, which only a `tests-at-boot` build can make (SR10303) |
| SD reader self-test (x86) | drivers/sdhc.rs:3148 | wrote and restored a blank scratch sector of the seated card at every boot | SD card, raw | writes only in a `tests-at-boot` build; else the read-only DRYRUN line (SR10303) |
| Typed `tests cardladder` (aarch64) | arch/aarch64/syscall.rs:16370 | the boot battery, typed on a running machine | boot FAT | only the legs whose files are in /BOOTTEST; none that writes the UnaFS volume, drops snapshots or sets the clock; SKIPs while rows 6-8 belong to programs |
| SDHC4C boot record (x86, every image) | fs/fat.rs:4415 | wrote 512 bytes over the start of any /UNALOG.BIN of 64 KiB or more in one run, at every boot, no restore | SD card FAT | written only when the file starts with our own record, or is an unused 64 KiB reservation (one fill byte, 0x00 or 0xAA); else one serial line and no write |
| `storm <n> fat`, raw leg (Pi, typed) | shell.rs:6842 | rewrote the second-last sector of a stick whose FAT does not mount, up to 300 times, and restored it from RAM | USB stick, raw | only when that sector is all zero; else a plain line and no write |

## Left

| Fixture | file:line | What it destroys | Volume | Why it is left |
|---|---|---|---|---|
| USB bring-up write test | drivers/xhci/mod.rs:13398 | rewrites one sector near the end of a stick with no table and no FAT in sector 0, then restores it from RAM | USB stick, raw | on every image, at stick bring-up; xhci/mod.rs is a guarded file. The change is written out for its owner. HAZARD: QUEUE USBWBLANK |
| PREFS-FIXTURE | prefs.rs:910 | writes over the `general` preferences file, then restores the saved bytes | preferences | on every image line, run only by the `tests` verb; restores from RAM, so a cut between loses the person's file. HAZARD: QUEUE PREFSFIXTURESTORE |
| PREFS-UNSET | prefs.rs:1985 | writes over or removes preference domain files, then restores the saved bytes | preferences | as PREFS-FIXTURE. HAZARD |
| PREFS-UNSET-BUS | prefs.rs:2187 | as above | preferences | as PREFS-FIXTURE. HAZARD |
| PREFS-UNSET machine and road legs | prefs.rs:2413 | as above, session and machine files | preferences | as PREFS-FIXTURE. HAZARD |
| AUTOLOCK preference legs | tests.rs:5031 | deletes the lock preferences domain, then restores its bytes; two sibling legs store an unset key | preferences | runs only in a session holding the fixture credential; restores from RAM like PREFS-FIXTURE, so a cut between loses the person's lock settings. HAZARD: QUEUE PREFSFIXTURESTORE |
| home-acl, epoch, ident | arch/aarch64/syscall.rs:24889 | opens a fixed name with create, then deletes it | boot FAT (`/` or `/boot`) | safe-by-reason: compiled only under `loginst`, the QEMU login image, which no person's card gets |
| login chain (12 fixtures) | fs/users.rs:1332 | creates, changes and removes accounts in the users store | users store | safe-by-reason: compiled only under `loginst`, the QEMU login image, which no person's card gets |

## Read and harmless

- RAM or mock volumes only: DISKFULL, QSTAMP, VFS-1, MTPWRITE (an emulated phone), UNAFSGROW leg 1, the xts, keyring,
  filesearch and geodebackup format checks.
- ROOTDISK2 removes only the probe folder its own create made. SONDEREC writes the next free name. UPDATEUI already skipped
  when a stage existed. USERSREADY and HOMEPRIV do not delete or overwrite.
- `resetq` and `resetfollow` already put an unset preference back to unset.
- Product code reached from fixtures (the shell verbs, screenshots, the bond, users and preferences stores, the uninstaller)
  is listed in `unaos/scripts/fixture-unlink.allow`.

## What the gate does not see

It works on tokens inside one file. A helper in another file, a closure handed to `register`, a method call and a raw `.write(`
are outside it. Of the two boot batteries it checks which root their own code mounts, not what the ring-3 programs do.
