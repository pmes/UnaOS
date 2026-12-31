# exec-join r44: lane verdicts, one line each, with the sha they ran on

A truncated run is not a pass. Reds are listed, not explained away.

| lane | sha | verdict line |
|---|---|---|
| login | 227eb2e6a | MBENCH FAIL — 34/34 required witnesses, 21 forbidden hit(s), 20391 lines scanned, 3 unreachable FORBID(s) [full wall 2100.7s] |
| twoboot | 227eb2e6a | TWOBOOT: boot1=desktop-built boot2=console wall_s=50 -> PASS |
| arm | 227eb2e6a | aarch64 test complete |
| kernel8 | 227eb2e6a | MBENCH FAIL — 136/139 required witnesses, 13 forbidden hit(s), 37618 lines scanned, pending 1/1 matched, 34 unreachable FORBID(s) [full wall 700.6s] |
| x86 | 227eb2e6a | TRUNCATED at about 31 min |
| check | 227eb2e6a | FAILED: gates rc=1; 98 legs rc=0; two knobs with no leg (tests-at-boot, genet_fsroute) |
| gates | c28ece51c | GATES: 30 run 27 green -> FAIL (glassauth, deps, kernelwall red=76) |
| native | c28ece51c | x86_64 test FAILED — the serial log carries fault text (24 red lines) |
| gates | a23ebab78 | GATES: 30 run 28 green -> FAIL (deps 37 failing, kernelwall red=61) |
| native | a23ebab78 | x86_64 test FAILED — the serial log carries fault text (20 red lines; the account staged on the card was refused, not kernel-owned) |

## gates-4 and native-4, on c256f63bc

- gates: `GATES: 30 run 28 green -> FAIL` (deps: 91 crates, 37 failing; kernelwall: red=57).
- native: `❌ x86_64 test FAILED — the serial log carries fault text`. Ended by itself at the lane's wall, rc=1. 18 red lines. Host load during the run about 6 to 8, 11.71 at its end; other builders were running.

| red | cause as read | cured in exec-join-stage (not yet run) |
|---|---|---|
| TEXTSCALE overlap=12 | this branch's own 18dbbdf5a: every long label wrapped, not only the update sentence | yes |
| UPDATEUI 3/7, ROOTDISK2, BOOTFAT | the fixture ran with nobody signed in | yes |
| LOGINRENDER 1969 ms (bound 100) | product: the name index was built on the task that draws, again at the second login | yes |
| LOGINECHO 104 ms (bound 16) | perhaps the same; not shown | see the next run |
| GATESTEAL, CONSOLEPICK | the usb-pump waited 44 s for the login battery's disk turn | yes |
| DESKTOPBUILT 38894 ms | perhaps the same; not shown | see the next run |
| JOBSCAN, JOBSUI | ran before the scan they judge | yes |
| OVERLAYS | read a notification's window for the Launcher's | yes |
| PINCHZOOM | its windows lay below the desktop | yes |
| SCROLLVIEW | compared paints in two faces while the font lock was busy | yes |
| zeolite DNS sinkhole | the launcher gave up at 40 s | yes |
| FILESEARCH 30 ms, PUMPWEDGE 2143 ms (bound 2000), PREEMPTOFF one not-fired of three | time bounds; to be measured alone | no |

NOT RUN, as meant: INSTALL, VERDICTS, TESTF, PREFSBUSY, STARTSCENE, SHIMMERIDLE, VEILCOST.

## gates-5 and native-5, on d0a1b392b

- gates: `GATES: 30 run 28 green -> FAIL` (deps: 91 crates, 37 failing; kernelwall: red=55).
- native: `❌ x86_64 test FAILED — the serial log carries fault text`. Ended by itself at the lane's wall, rc=1. Host load 5.29 / 5.40 / 5.73 at its end; other builders were running.
- Green now: LOGINRENDER 39 ms (bound 100), LOGINECHO 7 ms (bound 16), DESKTOPBUILT 270 ms, UPDATEUI (`boot=refuses-writes said_before=1 said_after=1 staged=0 sentences=9/9 keeps=24/24`), ROOTACL, JOBSUI, UNINSTALL. No red from GATESTEAL, CONSOLEPICK, ROOTDISK2, BOOTFAT, OVERLAYS, SCROLLVIEW, the DNS launcher, PREEMPTOFF.
- NOT RUN, as meant: VERDICTS, TESTF, PREFSBUSY, STARTSCENE, SHIMMERIDLE, VEILCOST.

| red | cause as read | cured after this run (not yet run) |
|---|---|---|
| PINCHZOOM swipe=bad | PRODUCT: with only a banner up, the desktop taking the front was placed above every window opened later (`wm::focus_changed`) | yes, SR10994 |
| ABIMAGE, KELFSTAGE | expected a staged update on a startup partition that refuses writes | yes: they expect the refusal, as UPDATEUI does |
| INSTALL | ran before the hook that says NOT RUN was in place | yes: no hook to wait for |
| MEMROOM kill | likeliest: the fixture took another program's memory slot for its own | yes: the slot of its own launch |
| SETTINGSMAP live | read the window before it had painted the tab | yes: waits for the state |
| SOFTYDOTS cam, TEXTSCALE overlap=1 | likeliest: a text measured in one face and painted in the other while the font lock was busy | yes: compared again when that happened |
| PUMPWEDGE x4, 2046 to 2096 ms (bound 2000) | the usb-pump, re-homed by GATESTEAL's fixture, shares core 2 with a Linux program that held a descriptor's lock 2712 ms (`fd.rs:43`) with interrupts masked | no |
| JOBSCAN 69 ms (bound 50), FILESEARCH 31 ms (bound 2) | time bounds; to be measured alone | no |

## gates-6 and native-6

- gates-6, on 401a92c86: `GATES: 30 run 28 green -> FAIL` (deps: 91 crates, 38 failing; kernelwall: red=55).
- native, first try on 401a92c86: it did not compile (`tests deskfloor`). The type-check legs do not cover this lane's features. Nothing ran.
- native-6, on 5f9d84820: `❌ x86_64 test FAILED — the serial log carries fault text`, rc=1, ended by itself. Host load 5.33 / 5.41 / 5.83 at its end; other builders were running.
- Green now: DESKFLOOR, PINCHZOOM (three times), ABIMAGE and KELFSTAGE (`boot=refuses-writes`), MEMROOM, SETTINGSMAP live, SOFTYDOTS, TEXTSCALE. INSTALL says NOT RUN again. DESKFLOOR was not run red on its own: PINCHZOOM in native-5 is the red of that fault.

| red | cause as read | cured after this run (not yet run) |
|---|---|---|
| SOFTY | likeliest: a composite pass refused by another core, read as if it had painted | yes: waits up to 2 s for the band |
| SETTINGSMAP reload | the preference fixture put the whole settings tree back over a setting another fixture had written meanwhile | yes: only its own two domains |
| PREEMPTAUDIT switched=5 | likeliest: the card leg counted switches after its hold had ended | yes: counted inside the hold |
| PUMPWEDGE x2, 2014 and 2031 ms (bound 2000) | as in native-5: a Linux program's one large write | no |
| LOGINECHO 25 ms (bound 16; 7 ms in native-5) | time bound | no |
| JOBSCAN bar_ms=252 (bound 200), max_chunk_ms=36 (bound 50) | time bound | no |
| FILESEARCH 21 ms (bound 2) | time bound | no |

## x86-7, fat-7, sockclose-7 and pages-7, on 57f82fb48

All four ended by themselves. Host load: x86 3.90 at its end, fat 4.22, sockclose 3.92, pages 10.08 (other builders).

| lane | verdict line |
|---|---|
| x86 | MBENCH FAIL — 9/9 required witnesses, 39 forbidden hit(s), 12655 lines scanned, 1 unreachable FORBID(s) [full wall 1800.8s] |
| fat | MBENCH FAIL — 45/46 required witnesses, 7 forbidden hit(s), 5758 lines scanned, 13 unreachable FORBID(s) [full wall 900.9s] |
| sockclose | sockclose-lane: -> PASS (WIRE: guest_connections=107 ended_by_fin=106 ended_by_reset=1 never_ended=0) |
| pages | aether-pages: closed: no line with ('[sysmenu] quit owner=', 'answer=closed') in 20 s; 10 steps before it -> FAIL |

Red names, x86: USBSTOR, MACHINESTORE, ROOTACL, PREFSBUSY, UNINSTALL, MENUBATT, DOCKID, TEXTEDIT, vugres, DOCKPIN, SETTINGS-USERS, APPMENU2, DESKTOPCRAFT veil, STARFIELD, TEXTSCALE, REASK, KEYCHARS, SCROLLVIEW, SETTINGSMAP (reload, switch), TEXTSCALE2. The image has no login and no UnaFS root, and its disk refuses writes.
Red names, fat: DMG-REFUSE, RING-3 FAULT bg-user, MACHINESTORE, ROOTACL, PREEMPTOFF not-fired.

## login-7, on dbd202218, and x86-8, on d3c1531e7

Both ended by themselves. Host load at the end: login 3.97, x86 7.29 (type-checks of the next cures ran beside it).

| lane | verdict line |
|---|---|
| login | MBENCH FAIL — 32/34 required witnesses, 23 forbidden hit(s), 21146 lines scanned, 3 unreachable FORBID(s) [full wall 2101.0s] |
| x86 | MBENCH FAIL — 9/9 required witnesses, 11 forbidden hit(s), 12329 lines scanned, 1 unreachable FORBID(s) [full wall 1800.9s] |

x86 went from 39 forbidden hits to 11; sixteen lines say NOT RUN with the reason.

| red | lane | cause as read | cured after these runs (not yet run) |
|---|---|---|---|
| LFNMV | login | a sign-in fixture's person was at the glass, and the test's `mv` ran as that person | yes: the ladder runs as a fixture |
| WINX-3 status 0x7b | login | the logout fixture closed the program's window while it ran | yes: run again when a login or logout passed under it |
| a program's end closed the sign-in screen's window | login | product: the window number had been reused | yes: SR10996, owner and generation |
| PREEMPTOFF not-fired, PREEMPTAUDIT held-before | login, x86, fat-7 | product: a USB transfer lost its hold on the core to another core's | yes: SR10997 |
| MACHINESTORE, ROOTACL | login | the root is not the native volume there | yes: NOT RUN (in x86-8) |
| PUMPWEDGE x4, 2091 to 2203 ms (bound 2000) | login | beside a core at 100 % painting every window again and again | SR10998; whether it cures these is not known |
| SINKALL player, backsteps=2 | login | the sound clock went back twice; passed on 227eb2e6a; not found | no |
| BIGWIN reuse=0 | x86 | likeliest: another task took and gave a run between the two | yes: a second round |
| MENUBATT jitter_paint=true | x86 | the bar painted for something else in that pass | being changed |
| USBSTOR | x86 | the lane's stick is the install fixture's blank disk | no: lane setup, for the seat |
| DESKTOPCRAFT veil 501/425 and 432/359 µs, STARFIELD 422 and 681 ms (bound 400) | both | time bounds | no |

## 2026-12-30, evening

- fat-8 on 0605eefd1: `✅ MBENCH PASS — 46/46 required witnesses, 0 forbidden hit(s), 5769 lines scanned, 14 unreachable FORBID(s) [full wall 901.1s]`
- sockclose-8 on 0605eefd1: `WIRE: guest_connections=107 ended_by_fin=106 ended_by_reset=1 never_ended=0`, `sockclose-lane: -> PASS`
- pages-8 on 0605eefd1: `aether-pages: the certificate store: no line with (':: AETHER: trust ',) in 180 s; 3 steps before it -> FAIL` (SR10999; cured since, not rerun)
- install-1 on 185ba3001, partition leg: `❌ x86_64 test FAILED — the serial log carries fault text` (SR11001: `panicked at crates/kernel/src/video/instgui.rs:532:43: range end index 65 out of range for slice of length 40`)
- install-1, ssd-blank: stopped by the builder in its 9th minute, no verdict. The lane had typed nothing (SR11002). Typed by hand in the same guest: `install ssd --dry-run` answers `verdict=blank`; `install ssd --write` ends `:: SELFINSTALL: files=0 bytes=0 ms=0 verified=0 reason=ESP format/clone failed -> FAIL ::` (SR11003).
- install-1, the other legs: not run. boot-beside has not been shown red.
- beside-red1 on 3e3439708: no boot. `❌ banner-cert: the banner and the artifact DISAGREE — this media is red.` (`wc`'s witness exists only in an image with accounts), `❌ test-install: no card to install from`.
- beside-red2 on 3c2b410bd, stopped by the builder, no verdict: from a card on the second SATA port the dry run answers `:: INSTALL4: beside port=1 free=935936..12582878 esp=512 unafs=5174 slots=2,3 existing=2 -> DRY ::`, the write `:: INSTALL4: beside REFUSED reason=grant-slot-held — nothing written ::` (SR11002: the lane's setup).
- beside-red3 on b40186400, no verdict on the install or on boot-beside: from the USB stick the write went through the table and the files (`[install] beside table=ok slots=2,3 …`, ten files `ok=1`) and the lane's 600 s ended it at `[install] unafs mirror 2560/4096 MiB`. The image check passed: LBA 0, both old entries and the APFS first MiB unchanged. The disk of the unfinished install does not start: `BdsDxe: No bootable option or device was found.`
- beside-red4 on 7850dabeb (no cure of exec-storage in it): the install failed after 1024 MiB. `[ahci] cmd timeout port=1 cmd=0x35 lba=4422848 ms=99 bound_ms=99`, `[install] unafs mirror FAILED err=Io (SourceMoved = the live volume committed during the copy; re-run when idle)`, `:: INSTALL4: beside port=1 table=ok old=2/2 untouched=3/3 esp=512 unafs=5174 cloned=0 files=10 verified=10 fsck=skip ms=196915 -> FAIL ::`. boot-beside: `BdsDxe: No bootable option or device was found.`, as wanted of a failed install. It is NOT the red of SR11000: no finished install, so no start to judge. Stopped by the builder in that leg. These three lines are the red of INSTALLWAIT (522d5a622): one slow write ended an install. They are not a red of COPYWATCH (2f0970e9f): the error is Io, not SourceMoved.
- Order of the beside start's two runs, by the seat's decision: GREEN first, on the stage tip with exec-storage's cures; then the RED, by putting the saved kernel of 7850dabeb (sha256 702fa0e0ac19…, no cure in it) on a copy of the disk the green install wrote and starting that. Only the kernel differs.
- beside-green1 on 7c529e70a: no boot. `./arroyo: line 15944: local: can only be used in a function`, `❌ test-install: no card to install from`: a fault of the lane, cured in the next commit.
- beside-green2: stopped by the builder before any boot (exec-storage 04886df91 was merged first).
- beside-green3 on 55574888a, GREEN: `✔ INSTALL4 ssd-beside -> PASS`, `✔ INSTALL4 beside-image -> PASS`, `✔ INSTALL4 boot-beside -> PASS`; the other six legs NOT RUN (rc 2, never a pass of the lane). The builder process of the ssd-beside leg was ended by hand after the guest had quit: it was sleeping out its 1800 s wall (cured in the next commit).
  - Install: `:: INSTALL4: beside port=1 table=ok old=2/2 untouched=3/3 esp=512 unafs=5174 cloned=4096 files=13 verified=13 fsck=ok ms=71329 -> PASS ::`; 71 s in the guest.
  - Firmware names: `✔ long names: the three Wi-Fi firmware names are on the new boot partition, bytes the same`.
  - INSTALLWAIT: `[typist] slow: the disk was held for 8 s: writes=14 mean_ms=499`, no `[ahci] cmd timeout` in the capture, and the PASS above. The red is beside-red4.
  - COPYWATCH: `[install] unafs mirror done 4096 MiB ms=34749 saved_meanwhile=1 rounds=1 again_kib=1536`: a save landed during the copy and 1536 KiB were copied again. No red of COPYWATCH has been shown.
  - Start from the installed disk alone: `[vfs] root = boot volume serial=0xdc11039e source=ahci5 match=/KERNEL.ELF sha=55574888 … matches=1`, `:: UNAFSX86: root=unafs src=ahci:5 blocks=1324787 gen=69 home=/home boot=ahci5 -> PASS ::`.
- SR11000's RED, shown AFTER the green, by hand and not by the lane: a copy of the disk beside-green3 wrote, with only KERNEL.ELF replaced by the saved kernel of 7850dabeb (sha256 702fa0e0ac19…; loader and KELF.SHA left as installed, so the loader says `hash=unverified why=stale` and starts it), the only disk, the lane's firmware file: `[vfs] root -> NONE reason=kernel-not-found-on-any-volume sha=7850dabe matches=0 … ahci5=present candidates=1`, `[vfs] root-pass NONE … waited=30000ms threshold=30000ms`. No UNAFSX86 line.
  - Control: the green kernel put back on that same copy the same way: `matches=1`, `:: UNAFSX86: root=unafs src=ahci:5 blocks=1324787 gen=72 home=/home boot=ahci5 -> PASS ::`.
- install-2 on 696fe0de9, the whole lane: RED (rc 1). The nine disk checks are all `-> PASS` (ssd-blank, boot-blank, ssd-beside, beside-image, boot-beside, ssd-cut, ssd-rerun, rerun-image, boot-rerun). The partition leg is red: `❌ MBENCH FAIL — 0/26 required witnesses, 10 forbidden hit(s), 4644 lines scanned [full wall 323.0s]`, `❌ x86_64 test FAILED — the serial log carries fault text`.
  - The 26 missing witnesses: the boot tests ended at about 160 s of the leg's 180 s wall, `install` was typed at the end and nothing after it. A truncated run says nothing about the installer. The leg's wall is 600 s from the next commit.
  - The failed tests of that boot, host load about 15 at its end: SERWIRE (`capped_b=218 want_b=201`), SERIALTX (`unmasked_b=260 want_b=195`), USBSTOR (`reason=unmountable-disk refused=1`), LOGINRENDER (`handler_max_ms=155`, bound 100), BIGWIN (`edge=fail(unseen)`), DISKSICK (`flush_missed=FAIL`, `fat=FAIL(not-busy)`), INPUTSTALL (`key_queue_max_ms=2912`). SERWIRE and SERIALTX are therefore not after-effects of install-1's panic.
- Correction to install-2: `install` was typed into the boot tests, not cut off by the wall. The typist waited for `:: zeolite: resolver bound :53`, which since the tests run on a task of their own (fbef7b593) comes long before their end (about 340 s here). The words went to a test's window.
- part-1 on 63da1e2a0, the partition leg alone (no other guest of this seat; host load 12.14 at the start, 7.96 at the end; other builders at work): `❌ MBENCH FAIL — 0/26 required witnesses, 18 forbidden hit(s), 7506 lines scanned [full wall 733.1s]`, rc 1. Nothing reached the shell (the marker above); no verdict on the installer.
  - PASS now: SERWIRE (`capped_b=201`), SERIALTX (`unmasked_b=195`). Not judged: INPUTSTALL (no line: no input event finished).
  - FAIL again: USBSTOR (same line), LOGINRENDER (`handler_max_ms=1487`), BIGWIN (`edge=fail(unseen)`), DISKSICK (`flush_missed=FAIL`, `fat=FAIL(not-busy)`, twice).
  - New in this boot, which ran longer: DESKTOPCRAFT (`veil=OVER(642/397)`), STARFIELD (`gen_ms=692`), ZOOM (`present_us=13191 budget_us=4000`, `why=furn-rows`), PERFHUD (`paint_us=5180 budget_us=300`).
- part-base: the same leg on exec-join 7850dabeb, kernel untouched, with nine changed lines in `unaos/arroyo` (the typist's marker, the wall, the `part` leg); load 18.40 at the start, 7.72 at the end; this seat's own host tests paused. rc 1, the capture is `truncated`: the kernel panics in every boot at `crates/kernel/src/video/instgui.rs:532:43` (SR11001) about 25 s in and starts again, so nothing was typed.
  - Red on the base: SERWIRE (`capped_b=0 … uncapped_b=218 residue=7`), USBSTOR (the same line), MENUBATT, SINKDRAIN, SERIALTX, SERWIT-1B, PREEMPTAUDIT, STACKROOM. Red there and not in part-1 on the stage: MENUBATT, SINKDRAIN, SERWIT-1B, PREEMPTAUDIT, STACKROOM; some may follow from the panic.
  - Not reached on the base: LOGINRENDER, BIGWIN, DISKSICK, INPUTSTALL, DESKTOPCRAFT, STARFIELD, ZOOM, PERFHUD. The base says nothing about them.
  - The same base panic and the owner's image: by reading, `video/instgui.rs` is compiled only with the feature `instgui`, which only `UNAOS_INSTGUI=1` arms; `unaos/scripts/image-line.env` does not set it (its comment says it was taken off, R86). The line does set `UNAOS_INSTALLDEMO=1`, the typed `install` verbs, which does not bring `instgui` in (`instgui` brings `installdemo`, not the other way). So the owner's image cannot reach that panic, on 7850dabeb or later. It belongs to the lane's image, which arms the installer window.
- part-base2 (queued) is 7850dabeb plus ONLY the SR11001 cure in `video/instgui.rs`, and the lane script's nine lines. It is not exec-join as it stands; it is there to show the tests the panic hid.
- part-2 on ecc5ad3b6 (stage; load 11.44 at the start, 4.96 at the end), the partition leg alone: rc 1. The INSTALLER check in it is complete: `❌ MBENCH FAIL — 26/26 required witnesses, 16 forbidden hit(s), 8825 lines scanned [full wall 904.0s]`, `:: INSTALLVERB: wrote part=2 files=4 bytes=61952 verified=4/4 -> PASS ::`, `:: INSTALLVERB: neighbours untouched=4/4 -> PASS ::`, `:: INSTALLVERB: install target=global:part1 err=NotBlank — nothing written ::`, `[wc-x] instgui part-install part=4 refused (TooSmall) — nothing was written`. The forbidden hits are all failed boot tests, none is a line of the installer.
  - Failed tests: BIGWIN and WMCAP (`reason=no-big-bin`), vugres (`pos=false … done=0`), DISKSICK (twice), DHCPRENEW (`first=0`, PASS in its second run), DESKTOPCRAFT (`veil=OVER(447/364)`), STARFIELD (`gen_ms=499`), INPUTSTALL (`key_queue_max_ms=1 comp_max_ms=1554 hid_gap_max_ms=38`).
  - `no-big-bin`: BIG.ELF was built and on the card. `tests diskslow` had closed the disk it lies on (`[ahci] the disk on port 5 is closed until restart: a fixture refuses it`) one line before the test read it.
  - PASS now: LOGINRENDER (`handler_max_ms=76`), SERWIRE and SERIALTX in their new form (SR11005), ZOOM, PERFHUD. USBSTOR `-> NOT RUN :: reason=no-file-system-on-disk refused=1`.
- part-base2: exec-join 7850dabeb plus ONLY the SR11001 cure in `video/instgui.rs`, and the lane script's nine lines. Load 5.93 at the start, 10.90 at the end; no other guest of this seat. rc 1: `❌ MBENCH FAIL — 26/26 required witnesses, 24 forbidden hit(s), 8837 lines scanned [full wall 906.5s]`. Counted apart (scripts/old-red.py, run by hand on the capture): `installer: witnesses 26/26, forbidden 0`.
  - Red: SERWIT-1B, SINKDRAIN, USBSTOR, MENUBATT, LOGINRENDER (`handler_max_ms=1064`), BIGWIN (`reason=no-big-bin`), PUMPWEDGE (twice), DISKSICK (twice), vugres (`pos=false neg=false … done=2`), DESKTOPCRAFT (`veil=OVER(467/342)`), STARFIELD (`gen_ms=431`), INPUTSTALL (`comp_max_ms=1356`).
  - PASS: WMCAP, ZOOM (`present_us=8151`), PERFHUD (`paint_us=35`), DHCPRENEW twice, SERWIRE, SERIALTX, PREEMPTAUDIT, STACKROOM.

Base against stage (part-base2; part-1 on 63da1e2a0 and part-2 on ecc5ad3b6):

| test | base | stage | judged |
|---|---|---|---|
| DISKSICK, INPUTSTALL, DESKTOPCRAFT, STARFIELD | red | red | OLD, rows in QUEUE.md |
| LOGINRENDER | red | red in part-1, PASS in part-2 | OLD, comes and goes |
| BIGWIN, vugres | red | red | on both; SR11009 is the cure, not shown yet, so they are NOT on the old list |
| WMCAP | PASS | red in part-2 | stage only; the disk was closed under it (SR11009), not shown cured yet |
| DHCPRENEW | PASS twice | red once in four runs | stage only; holds the merge until shown |
| USBSTOR | red | NOT RUN (SR11006) | the lane's stick has no file system |
| ZOOM, PERFHUD | PASS | red in part-1, PASS in part-2 | not red on the later tip |
| SERWIT-1B, SINKDRAIN, MENUBATT, PUMPWEDGE | red | not red in part-1 or part-2 | base only |

- Installer and fsck: the two unafs patches under review (repair, owner row) are not on the stage and come after the first boot, by the seat's decision. The installer's own check is the fsck dry run (`install/unafsmirror.rs`, `fsck(false)`), on which the install is gated; that is the `fsck=ok` in the INSTALL4 lines, unchanged.
- Type-check of 5ec9559c7 (scheduler cure SR11008, SR11009, SR11010, the two counts): x86-imageline, x86-lane-inst, x86-lane-native, arm-pi, arm-tegra-desk, each `errors=0`.
- The longest USB polling gap of the WHOLE boot, without the scheduler cure (from the `[lag] stall` and `[hid] gap split` lines; INPUTSTALL's own `hid_gap_max_ms` covers only its last 60 s):
  - part-1: 49 ms at 6.5 s, `holder=usb-pump:desktop-app`.
  - part-2: 50 ms at 228 s, `holder=hid-pump@mod.rs:18615`, `phase=svc:49 -> PASS-LONG`; then 38 ms at 263 s.
  - part-base2 (7850dabeb): 663 ms at 4.8 s, `holder=usb-pump:flight-recorder`, `[hid] gap split worst_ms=663 pass_ms=0 wait_ms=663 … who=usb-pump:17 -> WAIT-LONG`; then 69 ms at 73 s. Its two PUMPWEDGE lines also say `last_step=flight-recorder`. Not explained.
- sleepwake-tip3 on 4a33ebd49 (scheduler cure in it, the Linux layer and its tests in the image; load 12.20 at the start, 6.36 at the end): `:: SLEEPWAKE: cores=2 asked_ms=20 shut_ms=618 open_ms=20 bound=60 -> PASS ::`. The boot as a whole: `❌ MBENCH FAIL — 34/34 required witnesses, 43 forbidden hit(s), 8442 lines scanned, 3 unreachable FORBID(s) [full wall 604.9s]`; not judged here, left to the self-hosting builder. Longest polling gap 80 ms at 10.4 s, `holder=usb-pump:desktop-app`.
- install-tip3 on 4a33ebd49 (scheduler cure in it), STOPPED by the builder in the ssd-cut leg on the seat's word: no verdict of the lane. The partition leg had ended: `❌ MBENCH FAIL — 26/26 required witnesses, 12 forbidden hit(s), 8913 lines scanned [full wall 901.4s]`, in two counts `installer: witnesses 26/26, forbidden 0`, `boot tests: new red 1, old red 4, not run 17`.
  - PASS now: BIGWIN, WMCAP, vugres (SR11009), DHCPRENEW twice (SR11010), LOGINRENDER (`handler_max_ms=36`). One boot each.
  - New red: ZOOM, `px_ok=2 … why=pixel` (row ZOOMSHARED). Old red: DISKSICK, DESKTOPCRAFT (`veil=OVER(469/392)`), STARFIELD (`gen_ms=462`), INPUTSTALL (`comp_max_ms=1375`).
  - INPUTSTALL and LOGINRENDER with the scheduler cure against without (part-2): `comp_max_ms` 1375 against 1554, `handler_max_ms` 36 against 76. No difference can be read from one boot each.
  - Longest polling gaps of the boot: 42 ms (minute line 5905, `who=usb-pump:17 -> WAIT-LONG`), 31 ms at 3.2 s, 24 ms at 69.8 s, both `holder=usb-pump:desktop-app`.
- 43c4fd253 (scheduler cure) is taken out by 389354b08, the seat's decision: by reading, the first boot's road starts no Linux program; native calls sleep on a busy disk and do not yield in a loop; the cure's author calls its own verdict open after a 2.5 s keyboard gap with its two patches together. 389354b08 left conflict markers in LEDGER.md; 360380df2 removes them. The kernel's `arch` folder is again as before the cure.
- Type-check of 360380df2 (the scheduler cure taken out): x86-imageline, x86-lane-inst, x86-lane-native, arm-pi, arm-tegra-desk, each `errors=0`.
- road-beside-1, `./arroyo test-road beside` on 505825219 (the owner's image line, the boot list off, a Mac's partitions on the SATA disk): red, rc 1. The first user's password keys the card's system volume (`[keyboot] root keyed user=una handle=Global`), the 24 words are shown, the desktop comes, `[bootlist] list=absent path=/boot/TESTS.LIST (nothing runs)` and no line of the list. The dry run says `-> DRY`; the install says `:: INSTALL4: beside REFUSED reason=not-copyable — nothing written ::` and `[install] beside refused: not-copyable (cannot be copied: the system volume opens only with its key)`.
  - The disk from outside: `beside image: BAD — in-use entries=2 (want 4); ESP-typed entries are not two`, and nothing else: LBA 0, both old entries and the APFS head as they were. No start file. Started alone: `BdsDxe: No bootable option or device was found.`
  - The builder had read the fault at the check after the copy (`fsck_target`); the run shows it earlier, at the check before the first write (`foreseen`).
- road-trial-1, `./arroyo test-road beside` on exec-join-trial d7a650570 (505825219 + exec-storage-boot1 c16027f99; a trial, not reviewed): the lane said FAIL for one line it could not get (below). The road itself, one run:
  - `:: INSTALL4: beside port=5 table=ok old=2/2 untouched=3/3 esp=512 unafs=7222 cloned=4096 esp_files=12/12 system_read_back_mib=4096/4096 fsck=ok ms=44185 -> PASS ::`, `unafs grow: from=1048576 to=1849075 blocks (4096 MiB -> 7222 MiB) fsck=ok`, `beside image: OK`, `EFI/BOOT/BOOTX64.EFI` on the new boot partition, no line of the boot list.
  - The disk alone: `[keyboot] root unlocked handle=ahci via=password bound=now`, `seat store=unafs:/system/USERS.DAT src=unafs users=1`, `[desktop] built at=login ok`.
  - The lane asked for `:: UNAFSX86: root=unafs`, which a locked disk prints before its unlock and so never with that value. Cured in 512769e2c: for a locked root the unlock of that disk, the accounts and the home are asked for. The first half has not been rerun with that.
- road-later-1, on the stick and the disk road-trial-1 left (kernel d7a65057, the lane of 512769e2c):
  - both attached, started from the stick: `ROAD: kernel d7a65057 later, stick -> PASS`. The kernel comes from the stick (`[vfs] root = boot volume serial=0xd083ff2a source=global`), the system volume from the SATA disk (`root unlocked handle=ahci`). Nothing on the screen says so.
  - both attached, started from the disk: `ROAD: kernel d7a65057 later, disk -> PASS`. Everything from the disk; the stick's boot partition is mounted as a removable volume (`[volumes] mounted /volumes/UNAOS source=usb`). One FAIL line: `:: USBSTOR: boot_medium_kept=0 stick_at_boot=1 … -> FAIL :: reason=boot-medium-not-pinned`.
  - the disk alone, unlocked by the 24 words read off the picture: `ROAD: kernel d7a65057 later, words -> PASS`, `[keyboot] root unlocked handle=ahci via=words bound=now`. The login screen then asks for name and password; the lane typed the known password.
- The unafs host suite on af60fdf16: rc=0, 51 binaries, 428 pass, 0 fail, 9 ignored.
- install-tip4, the whole `./arroyo test-install` on 512769e2c (kernel sources of 360380df2: the scheduler cure taken out; load 7.13 at the start, 9.18 at the end; guests of other seats ran meanwhile), rc 1:
  - disk checks: ssd-blank, boot-blank, ssd-beside, beside-image, boot-beside, ssd-cut, ssd-rerun, rerun-image, boot-rerun, each `-> PASS`.
  - partition leg: `❌ MBENCH FAIL — 26/26 required witnesses, 16 forbidden hit(s), 9007 lines scanned [full wall 901.2s]`; `installer: witnesses 26/26, forbidden 0`; `boot tests: new red 1, old red 5, not run 17`.
  - The new red is SINKDRAIN (`on_cable=5`), red on the base too in part-base2 and part-base: OLD, row OLDSINKDRAIN, on the list from now on. No test was red on the stage only.
  - Old red: LOGINRENDER (`handler_max_ms=1378`), INPUTSTALL (`key_queue_max_ms=2808`, then `comp_max_ms=1395`), DISKSICK, DESKTOPCRAFT (`veil=OVER(642/494)`), STARFIELD (`gen_ms=612`).
  - PASS: ZOOM (`px_ok=3`), BIGWIN, WMCAP, DHCPRENEW twice.
  - Longest polling gaps of the boot: 55 ms at 5.1 s, 25 ms at 4.0 s, 22 ms at 70.6 s, each `holder=usb-pump:desktop-app`.
- road-m1, on 2499fd2ef (exec-storage-boot1 f9cc07a0c merged, both heap patches), the lane as it stood at that commit; what the lane of bdab37011 says of the same captures is added by hand:
  - beside: `ROAD: 2499fd2ef boot list off, typed install (beside), start from the disk alone -> PASS`; `:: INSTALL4: beside port=5 table=ok old=2/2 untouched=3/3 esp=512 unafs=7222 cloned=4096 esp_files=12/12 system_read_back_mib=4096/4096 fsck=ok ms=64123 -> PASS ::`. By today's rule RED: saving stopped, the dialog "Saving is paused" was up at the end, and "UnaOS is installed" never came on the screen (`road/m1-beside-5-paused.png`), though the log says `ending shown=1`.
  - blank: `ROAD: 2499fd2ef boot list off, typed install (blank), start from the disk alone -> PASS`; `:: SELFINSTALL2: plan=2 esp=512 unafs=4096 cloned=4096 fsck=ok boot_pick=sdhc -> PASS ::`. The ending is on the screen (`road/m1-blank-5-installed.png`; its title bar is cut: "UnaOS is install"). By today's rule RED: saving stopped during the copy and no dialog said so.
  - later stick, later disk, later words: each `-> PASS`. Started from the stick, the kernel files and the system volume are both the stick's (`source=global`, `unlocked handle=global`), "Two disks with UnaOS" is shown, and the disk's system volume is byte for byte as it was; from the disk, both are the disk's (`ahci5`, `ahci`). The disk start has the known USBSTOR FAIL line (row USBSTORNOCARD).
  - `allocator.rs:130` over all seven captures: 0 lines. Before the patch: 0 in six, 2 lines in later-1-words (175 ms). Counts, not a verdict.
  - The pauses: STICK-BUSY.txt. 3 of 5 boots from the stick with an install typed; the boot of `later stick` did not pause.
- install-m1, the whole `./arroyo test-install` on 2499fd2ef (load 9.45 at the start, 9.76 at the end), rc 1:
  - disk checks: ssd-blank, boot-blank, ssd-beside, beside-image, boot-beside, ssd-cut, ssd-rerun, rerun-image, boot-rerun, each `-> PASS`.
  - partition leg: `❌ MBENCH FAIL — 26/26 required witnesses, 8 forbidden hit(s), 8889 lines scanned [full wall 901.2s]`; `installer: witnesses 26/26, forbidden 0`; `boot tests: new red 1, old red 4, not run 17`.
  - The new red is S5DRAIN, by the seat's class OLD (row OLDS5DRAIN), on the list from now on; the lane printed it as new. Old red: LOGINRENDER, DESKTOPCRAFT, STARFIELD, INPUTSTALL (`comp_max_ms=1407`). PASS: ZOOM, SINKDRAIN.
  - DISKSICK: `-> PASS not_run=9`, twice, in a leg that ran its full wall. It does not say the disk faults are handled: this image writes no ATA sector, so the flush parts have nothing to test (`no-flush-built`: flush, flush_missed, fat), and its root is a FAT, so six parts have no UnaFS (`no-unafs`, `no-root-volume`: write_missed, window, buffer, save, over, reset_save). On 512769e2c the flush parts ran on a block read taken for a flush and were red for that (SR11105, row OLDDISKSICK). read, draw, after and slow_reset ran and passed.
  - Longest polling gaps of the boot: 31 ms at 3.9 s, 27 ms at 46.5 s, 26 ms at 5.0 s. `allocator.rs:130`: one hold of 66 ms in this leg (two lines; a census build), 0 lines in the seven other captures. No pause of saving in any of the eight.
- road-m2-cut, `./arroyo test-road cut --keep` (kernel 2499fd2ef, the lane of 09d974936; helped by hand: the first account was refused, the password was typed again): `ROAD: 09d974936 boot list off, typed install (cut), start from the disk alone -> FAIL`. The sha in that line is the lane's, not the kernel's; it names both from now on. Red for the two pauses (STICK-BUSY.txt) and for nothing else:
  - the machine went off after 2048 of 4096 MiB; the stick started again, was unlocked, and reached the desktop; `[install] beside again=1 table=kept`; `:: INSTALL4: beside port=5 table=ok old=2/2 untouched=3/3 esp=512 unafs=7222 cloned=4096 esp_files=13/13 system_read_back_mib=4096/4096 fsck=ok ms=55830 -> PASS ::`; the words of the ending are in the picture; `beside image: OK`; the disk alone reached the desktop.
  - the plain `install ssd --write` after the cut: `[install] REFUSED … a stranger's OS lives here — nothing was written (R20)` and `[install] stage=guard refused (UnaOS is already installed)`. Nothing is installed at that moment: half a copy is there. The known false sentence; its cure is with the storage builder.
- Type-check of e38e8bab2 (zoom, S5DRAIN, name index): x86-imageline, x86-lane-inst, x86-lane-native, arm-pi, arm-tegra-desk, each `errors=0`.
- road-m2-cut-blank (kernel 2499fd2ef, the lane of 09d974936): `ROAD: 09d974936 boot list off, typed install (cut-blank), start from the disk alone -> FAIL`, red for the two pauses and nothing else. Off after 2048 MiB; started again; plain `install ssd --write`: `:: SELFINSTALL2: plan=2 esp=512 unafs=4096 cloned=4096 fsck=ok boot_pick=sdhc -> PASS ::`, the ending in the picture, the disk alone to the desktop.
- The two image boots (scripts/image-line.env, a SATA root, and beside the line: a session opened by itself, the tests at the boot, the census; one guest at a time; 1200 s each):
  - image-stage 09d974936, load 12.27 at the start and 5.46 at the end, rc 1; image-base 7850dabeb, load 10.06 and 5.87, rc 1. Both: `❌ x86_64 test FAILED — the serial log carries fault text`. Installer lines forbidden: 0 and 0.
  - red on the stage only, 2: PREEMPTAUDIT SETTINGSMAP
  - red on both, 22: BTHID CLOCKPAINTERS DISKFLUSH DOCKPINS EHCIHUB FILESEARCH FIXTURERETAIN FOCUSSTEAL I8042 LAYERS LOGINRENDER MACHINESTORE PINCHZOOM PUMPWEDGE QUARRYHOVER RELAY-QUEUED-SET SCROLLBACK SCROLLVIEW SHOTMENU SOFTY STARFIELD WINDOWLIST
  - red on the base only, 5: DESKTOPCRAFT DISKSICK FONTCALM MEMROOM USBSTOR
  - NOT RUN on the stage 9 (the base's 8 and USBSTOR): INSTALL KELFSTAGE PREFSBUSY SHIMMERIDLE STARTSCENE TESTF VEILCOST VERDICTS, USBSTOR (`reason=no-file-system-on-disk`; the base says FAIL there).
  - PREEMPTAUDIT, stage: `ptp_yield=untaken … -> FAIL reason=ptp-yield` twice, then `ptp_yield=ok -> PASS`; base: PASS three times. In all other kept captures `untaken` is not there once (reds of the same test for other reasons: `loan-wait` in part-base, `switched` in native-6). The test gives a waiting disk task one window of 3 ms to take the USB controller. No commit of the stage changes the loan (`block.rs` differs in one other place) or, after the revert, `sched.rs`.
  - SETTINGSMAP, stage: PASS (`keys=120/120`), later FAIL (`keys=122/123`, `[settings] keys miss tab=Hardware stop=10`); base: PASS twice. Red before on the stage for other counts: native-5 (`keys=104/104`) and the first native run (`90/90`). No commit of the stage changes `video/settings.rs`. Why the ring of that one row was not on the glass is not known.
  - DISKSICK with every part run: PASS three times on the stage (`save=ok(ms=18013 draw_ms=108 beat_ms=24)`); base PASS, PASS, FAIL (`save=FAIL(draw)`, `draw_ms=236`). FONTCALM: PASS on the stage (`turns_min=34`), FAIL on the base (`turns_min=1`).
  - PUMPWEDGE: 55 FAIL lines on the stage, 47 on the base, ages just over 2000 ms.
  - Longest polling gaps: 74 ms on the stage, 1008 and 993 ms on the base.
  - `allocator.rs:130`: one hold of 108 ms on the stage (task 47, census on), none on the base. The 175 ms hold of the boot log's ring is in neither, so these two boots show no before and after of it.
  - `tests zoom`: `px_ok=3 … again=0 moved=0 -> PASS`; the reading behind SR11011 is not shown by it.
- road-m3 on a fresh card of 4595a749f (kernel and lane the same; host load 5.7 at the start):
  - `ROAD: kernel 4595a749 lane 4595a749f boot list off, typed install (beside), start from the disk alone -> FAIL`: red for two pauses of saving and nothing else (STICK-BUSY.txt). `:: INSTALL4: beside port=5 table=ok old=2/2 untouched=3/3 esp=512 unafs=7222 cloned=4096 esp_files=12/12 system_read_back_mib=4096/4096 fsck=ok ms=78593 -> PASS ::`; the ending's words are in the picture; the disk alone reached its desktop.
  - `ROAD: kernel 4595a749 later, again -> PASS`: signed out by the typed `logout` and in again, `name-index ready (marked)` at both sign-ins.
  - `ROAD: kernel 4595a749 later, sick -> FAIL`: `tests diskslow` and `tests disksick` typed at the desktop on the installed disk alone. Both FAIL, and by reading they cannot pass there: `[tests] fixture=diskslow on=render`, and a disk command of the drawing task is given up after 99 ms by design (`bound_ms=99`, every injected fault), while the tests ask for waits of 1600 ms and more. At boot they run on another task and passed three times on 09d974936 (`slow_read=ok(1600)`). So this leg has shown nothing about the disk parts on an installed disk; the tests have to leave the drawing task, or say NOT RUN there.
  - By the seat's order `later sick` now says NOT RUN reason=fixture-on-render for a test that did not pass on the drawing task; the red line above stands as it was printed.
- Second image boots by his line: stage 09d974936 (load 10.86 at the start, 8.27 at the end), base 7850dabeb (14.79, 6.25). Both `❌ x86_64 test FAILED — the serial log carries fault text`; installer lines forbidden 0 and 0. These kernels do not hold SR11014.
  - Red on the stage only: none. PREEMPTAUDIT: `skip(order)`, then `ptp_yield=ok` twice, green on both sides this time; its class still waits for the storage branch.
  - Red on both, 21: BTHID CLOCKPAINTERS DESKTOPCRAFT DISKFLUSH DOCKPINS EHCIHUB FILESEARCH FIXTURERETAIN FOCUSSTEAL I8042 LAYERS LOGINRENDER MACHINESTORE PINCHZOOM PUMPWEDGE QUARRYHOVER RELAY-QUEUED-SET SCROLLBACK SCROLLVIEW SOFTY WINDOWLIST.
  - Red on the base only: CONSOLEPICK SETTINGSMAP SHOTMENU STARFIELD USBSTOR ZOOM. SETTINGSMAP there by another part of the test: `live=bad`, `keys=123/123`. On the stage PASS `keys=121/121` and `124/124`.
  - ZOOM: stage PASS `again=0 moved=0`; base FAIL `px_ok=2 … why=pixel`, the red SR11011 is about, on the kernel without its cure.
  - DISKSICK with every part run: PASS three times on the stage again. Longest polling gaps: 113 ms on the stage, 255 ms on the base. `allocator.rs:130`: one hold of 94 ms on the stage.
- The sweep for passes with a part left out (SR11016), by the new count on the kept captures, all names judged against the installer's old list:
  - image-stage: red 24, not run 50, not whole 21, green 264. image-stage2: 21, 49, 24, 264. image-base2: 27, 49, 22, 259. install-m1: 5, 45, 17, 166. Before it, only `-> NOT RUN` was counted as not run (9, 9, 8, 17) and the not-whole ones stood among the green.
  - No name that both base boots showed is without a line on both stage boots, and none green on both base boots has lost its green on both stage boots. USBSTOR is left out on the stage by the seat's rule (SR11006).
  - The nine disk checks and the road rest on lines without such a gap (25 captures looked at).
- The stage tip's own image boot (9408adf32, load 12.89 at the start, 8.10 at the end, 13.74 over the last minutes before): `❌ x86_64 test FAILED — the serial log carries fault text`, installer lines forbidden 0, red 25, not run 49, not whole 22, green 262. Against the two boots of 09d974936:
  - Red here, green in both: LOGINECHO `comp_max_ms=107` (bound 16; 8 and 9 there), MEMROOM `kill=FAIL cards=6` (`cards=5` there). MEMROOM has the same line on the base (image-base). LOGINECHO is a time bound on a busy host and is green on both base boots; it was red before on native-4 (104 ms) and native-6 (25 ms).
  - The four cures: SETTINGSMAP PASS twice `keys=121/121`, `124/124`, `again=0`; S5DRAIN PASS; ZOOM PASS `again=0 moved=1`: a pixel did move while it was looked at, the first run to show it, and the glass still matched; the name index `ready (marked)` at every open, no failed build met, so that patch's own case was not shown.
  - PREEMPTAUDIT: `ptp_yield=untaken` once, then `ok` twice. MACHINESTORE red as before. Longest polling gap 70 ms.

## The three lanes with a line a judge would once have taken with a part left out (1852ab90e, 2026-12-31)

One run each, one after another, on a busy host (load at the start 8.79, 7.62, 6.76; at the end of the last 8.02).

- fat-t3: `❌ MBENCH FAIL — 45/46 required witnesses, 0 forbidden hit(s), 5787 lines scanned, 14 unreachable FORBID(s) [full wall 901.3s]`. RED BY THE NEW RULE, the one of the three: x86-fat.spec:366 MOUNTCACHE, `a pass @ line 1538 left a part out: remount=skip` (`stage=skip` stands in the same line). Nothing else is missing.
- zenbook-t3: `❌ x86_64 test FAILED — the serial log carries fault text`; replay `❌ MBENCH FAIL — 18/41 required witnesses, 4 forbidden hit(s), 2640 lines scanned`. The run stopped early: `tests ec` was typed and `:: EC:` was not seen in 240 s, which is row ZENLANETYPIST (no shell window is open on that desktop). So WIFILEAVE (x86-zenbook.spec:97) was never printed and the new rule was not tried there. The four hits are two lines counted twice: `:: WCPAR: … speedup_pct=13 … -> FAIL` (once, then PASS three times) and `:: INPUTSTALL: key_queue_max_ms=127 comp_max_ms=2583 … bound=50 -> FAIL`.
- stria-t3: `❌ MBENCH FAIL — 0/5 required witnesses, 1 forbidden hit(s), 1531 lines scanned`. The program had no film to play: `:: STRIAAPP: reason=no-clip ::`, then `audio=none … -> SKIP`, which the spec forbids by itself. The new rule was not tried here either.

