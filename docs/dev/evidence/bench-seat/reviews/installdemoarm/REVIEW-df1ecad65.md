REVIEW: PASS WITH CONDITIONS

Branch exec-installdemoarm, df1ecad65, base bdd641a91. Read by sha only: the whole diff, the functions named below, and a
`git merge-tree` against exec-fixturesafe at 60ce314e1. Nothing was built or run. Paths are under unaos/crates/kernel/src/
unless they start with unaos/. Line numbers are df1ecad65 unless marked FS (exec-fixturesafe 60ce314e1).

The commit does what it says for the quiet boot, and it is better than the base: the base's Pi boot dropped every UnaFS
snapshot on the card on each boot (K8b, fs/unafs.rs:2026-2034; K8c, :2267-2275). Conditions C1 and C2 must hold before an
image is cut from it.

## 1. The token

Sound in code.
- census.rs:140 `pub struct TestLane(())` has a private field. census.rs:143 `test_lane()` is its only maker, and it is
  `cfg!(feature = "tests-at-boot")`. The const assert at :148 stops a build that loosens the maker without the feature.
- Cargo.toml:1015 is `tests-at-boot = []`, and no other feature turns it on. No image-line env sets it.
- install/mod.rs:343 `run_demo` and install/partition.rs:1017 `run_fixture` take the token by value. Their only caller is
  install_probe_once (:415). Without the token the same "armed, verbs only" line prints and `live_media_leg` still runs.
- drivers/sdhc.rs:3151 and arch/aarch64/syscall.rs:16304 only ask `.is_some()`. They hold by the `if`, not by the type.
  The multi-block test (w2) is reached only after w1 has written and restored (sdhc.rs:3304), so it is off too.

C4, a hole beside the token: unaos/builder/src/main.rs:843 arms the feature with `is_ok()`, so UNAOS_TESTS_AT_BOOT set to
the EMPTY string arms it. unaos/arroyo:741 uses `-n`, so the same setting is off there and in arroyo's feature list.
unaos/scripts/boot-leg.sh says it passes the empty string on purpose, to mean off. Propose: the builder tests for a
non-empty value. The x86 media path compiles its kernel through the builder (unaos/arroyo:10239-10242), and the x86 image
line sets INSTALLDEMO, so a card cut with the empty value in the shell would carry the token and the disk-writing fixture. I also found no media verb (esp-*, kernel8) that refuses or clears UNAOS_TESTS_AT_BOOT=1 left in the shell.

What the typed words say before they write:
- `tests cardladder`: `:: TESTS: run cardladder ::` on the serial wire and nothing on the console. The console gets a
  result line only afterwards (tests.rs console_verdicts, :503). `tests list` shows only "CARDLADDER" as its description.
- `tests fatlfn`: the same. A second `tests fatlfn` in one boot returns without a word (fs/fat.rs:6171).
- Bare `tests` on this branch runs both, with everything else in the table. On fixturesafe bare `tests` runs nothing and
  `tests all` runs everything, after a usage line that says the tests write on your volumes.
C3: each word prints on the console, before its first write, what it will write and where.

Where they write on THIS branch:
- cardladder: the FAT ROOT, fixed names: SCRATCH.BIN, GROW.BIN, FRESH.BIN, DELME.BIN, A11.BIN, B11.BIN, DEFER.BIN,
  DEFER2.BIN, PERSF.BIN, PERSPUB.BIN, MF2F.BIN, CORRF.BIN, K2PRIV.BIN, K3REV.BIN, K5LCK.BIN, K9PA/K9PB.BIN, FDSUB, FDR0,
  FMA..FME.BIN, FMSUB, FMDIR, CLK3.BIN, GRNT.BIN, DIRNSD, DIRNS.TXT and others. Several legs delete a file of that name first.
- The live /UNAFS.ATR: K1-atr writes row 3 and then clears it (syscall.rs:18130-18183), so a real row 3 is lost.
- The native UnaFS root, fixed names (K4, K8a, K8b, K8c, F2, vfs2-native, rmdir). K8b and K8c first drop EVERY snapshot on
  the volume.
- fatlfn: /LFNTEST, no marker. `fatlfn_run` starts with a teardown of that folder (fs/fat.rs:6029).
So a typed `tests cardladder`, or bare `tests`, can destroy a person's data on this branch. That is C1: no image from this
branch without exec-fixturesafe merged.

## The merge with exec-fixturesafe (C2)

arch/aarch64/syscall.rs conflicts at every file leg (about two dozen hunks). Taking either side whole is wrong. This
branch's side drops the marked folder. The other side puts the writes back on every boot.
`battery::open()` sits inside the U9 hunk and `battery::close()` inside the last one, so both are easy to lose.
Neither may run on the quiet boot. If they do, /BOOTTEST is made on every shipped boot, and `close()` leaves the state
CLOSED, so every leg of the typed ladder then SKIPs ("closed: once per boot", FS fs/battery.rs `ready`).

    fn u7_ladder(demo_cpu, ram, disk) {
        ... ram head, atr_maybe_boot_rebuild, resolve, u7_run, u8 as on this branch ...
        if disk { let _ = crate::fs::battery::open(); }      // on THIS task: the scope is by the task that calls open()
        if disk && crate::fs::battery::ready("U9")  { u9_launcher(demo_cpu); }
        ... the same form for U10, U10-create, U10-delete, U11, U11-defer, U11-reuse, U11-reap, U6-grants, K1-atr,
            K1-persist, K1-corrupt, K2-liveenf, K3-revoke, K5-lockspan, K9-parity, FATDIRS, FATMOVE, CLOCK3-fat,
            K6-migrate, VFS2-fat, BANDY-GRANT, BANDY-RT, DIRNS, STOR2-MV, LFNMV ...
        #[cfg(feature = "witness")] if disk { battery-scope task, joined }      // straight after U6-grants
        #[cfg(feature = "k2_leave")] if ram { k2_metal_road(demo_cpu); }        // NOT k2_metal_launcher
        if ram && crate::fs::battery::ready("BANDY-STAMP") { bandy_stamp_check(); }  // quiet boot: state IDLE, so it runs
        if disk { k4_write / k8a / k8b / k8c / f2 / vfs2-native / rmdir }       // no `ready`: they act in the UnaFS root
        if disk { crate::fs::battery::close(); }                                // the last statement, after LFNMV
    }

- `tests cardladder` already runs u7_ladder on one task of its own ("card-ladder"), which is what the battery's scope needs.
- The seven UnaFS legs are not confined to /BOOTTEST by either branch. On fixturesafe they SKIP when a name is taken, and
  K8b/K8c also SKIP when any snapshot exists (FS fs/unafs.rs:1710, 1850, 2027, 2260, 2467). They auto-merge. Keep the
  fixturesafe bodies. So "a typed ladder is confined to the marked folder" is true of the FAT legs only.
- k2_metal: here `if ram` still writes /K2PRIV.BIN at boot in a k2_leave build with no token. No image line sets k2_leave.
  FS `k2_metal_road` (:20269) closes that.
- fatlfn: fs/fat.rs merges by itself and the result reads right: registered as a test, with the OWNER.TAG take-back kept.
- movewin_plant (syscall.rs:28264) is new since fixturesafe's base. It deletes and creates /MVPLNTA.TXT and /MVPLNTB.TXT in
  the root, before open(). Here it runs only with `disk && ram`, that is in a test-lane build. The fixture-unlink gate reads
  `u7_launcher`'s reach for bare `fat::mount()`, so it should ask for a row. I did not run the gate.
- fs/fat/replace.rs, fs/trash.rs, QUEUE.md and LEDGER.md also conflict. The replace.rs and trash.rs hunks are not in lines
  this commit touches. In replace.rs keep both the `r2` test and `remove_own_dirs(&mt)`. In trash.rs keep the on_removable refusal.
- kernelwall.registry: fixturesafe does not touch it, so the ceilings must be measured again after the merge.

Live desktop (read, not measured): the ladder's kernel-side legs use address-space rows 6, 7 and 8 as scratch identities
(syscall.rs:18296, 18663-18665, 18832, 18986-18988, 23416-23419) on the stated ground that the EL0 fixtures are done. Typed on a
running desktop, those rows can belong to a person's programs. `owned_clear_owner_asid(6)` (:18459, body :5658) drops that
program's grants and turns its unnamed private files public. `bus_mbox_clear(7)` and `(8)` drop its queued replies. K8a
turns autocommit off and drops the mount in two separate steps (fs/unafs.rs:1876, 1883); a write by another task between
them can be lost. At boot this was a small risk. Typed later it is a larger one. Propose: the word refuses while programs
run, or its console line says to close them first.

## 2. "Judged fine"

The builder's list is not in the commit, the ledger row or the scratch folder I looked in. I read the items your message
names, and swept the boot paths for direct block writers and for witness, selftest and probe_once calls in main.rs.
- UnaFS reclaim drain (unaos/libs/fs/unafs/src/fs.rs:3573, called from mount near :801): fine. It writes only when the queue
  on the medium is not empty. The queue is filled when a snapshot drop is recorded, so it finishes a drop already
  asked for, in one commit. A root with unknown compat bits is not drained. It can run on a UnaFS stick, on the same terms.
- u4, u5, u6, u6b launchers (syscall.rs:15666, 15781, 15932, ~16055): no file write. u6b opens HELLO.BIN to read.
- atr_maybe_boot_rebuild (:18111): writes only to move old ownership rows from UNAFS.ATR to the native store, reading each
  back before it clears the old one. Ordinary state.
- The first dirty-bit write on a stick (fs/removable.rs:529): ordinary state.
- vfs3_usb_mount_witness (fs/vfs.rs:2637) would create /usb/VFS3W.TXT on a person's stick. Nothing calls it in the tree.
  Propose deleting it or giving it the token.
- Still live: R2, xhci/mod.rs:13311 -> :13398, one sector of a stick, as the builder says. And R1 on this branch.

resolve_task (fs/removable.rs:734 -> fat.rs:7458, 7575 on). Safe repair of the contents, but a silent change to a name.
- Safe: it acts only on a stick whose clean bit is off, and only on exactly two names with one first cluster, one size,
  one kind and all other fields equal except the access date. It re-reads both under the lock before it writes. It frees
  no cluster and writes no FAT entry. Anything else is left. No file content is lost.
- Doing nothing is worse: deleting either name later would free the clusters under the other.
- Silent: it keeps the LOWER directory slot, not the newer name, so a file whose rename was cut can come back under its
  old name or in its old folder. The wire line gives sector numbers, not names. The person is told only "Disk mounted".
- C5: name both, on the wire and in the mount notice ("X was listed twice after an interrupted move. Kept A, removed the
  name B."). It need not ask first. The Pi's boot resolve (fat.rs:7672) has the same silence.

## 3. What boot lost

Nothing I found that a shipped image needs.
- Kept on every boot: the panel claim and `desktop_firmware::arm()`, the ownership rebuild, resolve_boot_once, the
  in-memory rungs, the read-only UnaFS mount check, the program loaders.
- No later task waits on a flag set by a removed rung. u7_run waits on U6B_LAUNCH_DONE, which is still set.
- K1-atr used to create UNAFS.ATR. Without it the rebuild finds no old rows and goes on.
- The x86 SD reader still says whether it would write, and where (DRYRUN).
- Specs: arroyo:77 exports tests-at-boot for test, test-fat, test-arm, kernel8-test, test-install and test-ptr, and there the
  ladder keeps its old order (`ram` and `disk` both true). x86-default.spec:270, 409 and 415 still get FAT-LFN, because
  `register` runs at once in that build. x86-witness.spec:970 accepts armed=0 or 1. pi4-desktop, pi4-barename and x86-zenbook
  specs require none of the moved lines.
- A Pi metal log judged by hand against ladder lines will no longer have them until `tests cardladder` is typed.

## 4. R1 (/UNALOG.BIN)

Not touched. The commit's two hunks in fs/fat.rs are at 4089 and 6165. fs/sdhc4c.rs, shell.rs (R3) and drivers/xhci (R2)
are not in the diff. fixturesafe has since fixed R1 (928e9a943) and changed R3 (547570839). I did not review those
two commits here. fs/fat.rs merges with no conflict.

## Conditions
- C1 No image from this branch alone. Merge exec-fixturesafe first or together.
- C2 Merge the ladder by hand in the form above: open/close only under `disk`, k2_metal_road, fixturesafe's UnaFS bodies.
- C3 `tests cardladder` and `tests fatlfn` say on the console what they write, and where, before writing. Cardladder also
  refuses, or warns, while programs run.
- C4 The builder treats an empty UNAOS_TESTS_AT_BOOT as off.
- C5 The duplicate-name repair names both names to the person.
C1 and C2 block an image. C3 and C4 are small and belong before the next image. C5 can be a queue row; it is not this commit's code.

## Not read
The bodies of all the ladder legs line by line, the Orin and x86 boot ladders beyond their calls, the builder's own list
(not found), fixturesafe commits after 2a4cee436 except where named, and any run on metal.
