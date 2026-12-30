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
