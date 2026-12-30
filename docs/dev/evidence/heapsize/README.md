# HEAPSIZE step 1 — what was run and what it printed (LEDGER SR10720)

Round 1 (6998fa191) is first, then round 2, which changed when the heap grows, then round 3, which changed the probe.

QEMU raspi4b, 1920x1200, `UNAOS_FBW=1920 UNAOS_FBH=1200 ./arroyo kernel8-test --desk <secs>`, one run each. The base is
75e278347. Nothing here ran on a board.

| | base (480 s wall) | this change (720 s wall) |
|---|---|---|
| heap window | 48 MiB | 256 MiB at 0x2000000 |
| free heap after the desktop is armed | 5,089,024 bytes | 220,116,488 bytes (`[heap]` line: 214,983 kB, ten seconds in) |
| frames pool | 864 MiB | 672 MiB |
| window / process limit | 37 / 12 | 201 / 64 |
| end | stopped: `memory allocation of 4194304 bytes failed` | ran to the end of its wall, no panic |
| pi4-regression.spec | FAIL, 134/139 required, 68 forbidden hits | FAIL, 135/140 required, 78 forbidden hits |
| pi4-desktop.spec | FAIL, 3/4 required, 34 forbidden hits | FAIL, 4/5 required, 39 forbidden hits |

Both runs exit 1. The two wall times differ and the base stopped early, so the hit counts are not comparable.
Why 256 and not 240: the mailbox says 960 MiB, which is over 900, and 32 to 288 MiB is free after every cut.

**Red in both runs:** U11-defer, u11fix park margin, K3-mount, `[wc-fv] focus-vis`, `[wc-g]` BLIT, `[wc-h]` AT-RISK,
SHARD-PRESS, VERDICTS. **Red only on the base:** the panic, `[wc-k]` rollup. **Red only with this change, cause not
established:** `[wc-j] vacate` (QUEUE FOLDFIXTURES already records it passing and failing across boots of one image) and one
`[wc-g]` RACE-PRESENT sample on window 1. One run each cannot say whether they come from this change. Type-checks were
running on the host during the base run. Also seen: `[wc-g] prof cks_after_us=` is about 8 times `cks_blit_us=` in the new
run and about equal in the base, over the same bytes; not looked into.

**The spec row was made to fail once.** `mib=256` was changed to `mib=240` in the pi4-regression.spec row and the captured run
was replayed with `mbench.py --replay`: the row went from ✅ to ❌ REQUIRE; the file was restored (sha256 equal to before).
The desktop row is ❌ on the base capture, which has no `[heap]` line.

## Serial lines, base

```
[frames] pool source=mailbox ranges=1 granules=432 mib=864 cut=low96,l2user,dtb,vc,above3g capped=0
[frames] free-bad pa=0x3be00000 why=map
[frames] free-bad pa=0x6001000 why=whole
:: FRAMES: src=mailbox granules=432 lo=0x6000000 hi=0x3be00000 runs=bottom-contig pages=top rejoin=1 refuse=1 pagerun=1 zero=1 free_kb=884736->884736 -> PASS ::
[wm] limit windows=37 procs=12 from=mem:47 (R90)
:: HEAP: size=50331648 used=24458360 free=25873288 largest=21819392 -> PASS ::
:: HEAP: size=50331648 used=39339608 free=10992040 largest=8613888 -> PASS ::
:: HEAP: size=50331648 used=39340104 free=10991544 largest=8613888 -> PASS ::
:: HEAP: size=50331648 used=42403120 free=7928528 largest=4624384 -> PASS ::
:: HEAP: size=50331648 used=45046192 free=5285456 largest=2564096 -> PASS ::
[wc-j] vacate close_painted=true close_desktop=true (5/5) owner_painted=true owner_desktop=true (5/5) -> PASS close_covered=5 owner_covered=5
:: HEAP: size=50331648 used=43075648 free=7256000 largest=4624384 -> PASS ::
:: HEAP: size=50331648 used=43035824 free=7295824 largest=4624384 -> PASS ::
:: DESK: desktop armed — the witness cascade released the panel, furniture may land ::
:: BGRUN-ST: slot reclaim PASS (14 bg launches, none reaped, no false table-full) ::
:: HEAP: size=50331648 used=45242624 free=5089024 largest=2383872 -> PASS ::
=== KERNEL PANIC ===
memory allocation of 4194304 bytes failed
```

## Serial lines, this change (HEAP lines after the eighth left out)

```
[heap] source=mailbox ram_mib=960 window=[0x2000000,0x12000000) mib=256 why=rule free_kb=262144 at=boot
[frames] pool source=mailbox ranges=1 granules=336 mib=672 cut=low32,l2user,dtb,vc,above3g,low96,heap capped=0
[frames] free-bad pa=0x3be00000 why=map
[frames] free-bad pa=0x12001000 why=whole
:: FRAMES: src=mailbox granules=336 lo=0x12000000 hi=0x3be00000 runs=bottom-contig pages=top rejoin=1 refuse=1 pagerun=1 zero=1 window=1 free_kb=688128->688128 -> PASS ::
[wm] limit windows=201 procs=64 from=mem:255 (R90)
[wc-g] win=1 seq=1 own=yes scale=1x app=0x42fe96120f8f26cb blit=0x384907a5f1f8325b civac=0x384907a5f1f8325b after=0x384907a5f1f8325b fbbad=2765/953120 occluded=0 occ=0/0 us=25352 rectscan_us=10222 slow=yes -> RACE-PRESENT
:: HEAP: size=268435456 used=24458360 free=243977096 largest=239923200 -> PASS ::
[wc-g] rollup win=1 scope=window samples=4 coher=0 race=1 blit=3 clean=0 slow=4 maxus=49629 wit_us=681509 frame_us=16667 -> RACE
:: HEAP: size=268435456 used=41959232 free=226476224 largest=221450240 -> PASS ::
:: HEAP: size=268435456 used=46083104 free=222352352 largest=219389952 -> PASS ::
:: HEAP: size=268435456 used=45980832 free=222454624 largest=214892544 -> PASS ::
[wc-j] vacate close_painted=false close_desktop=true (5/5) owner_painted=false owner_desktop=false (2/5) -> FAIL close_covered=5 owner_covered=5
:: HEAP: size=268435456 used=46088592 free=222346864 largest=214892544 -> PASS ::
:: DESK: desktop armed — the witness cascade released the panel, furniture may land ::
:: BGRUN-ST: slot reclaim PASS (66 bg launches, none reaped, no false table-full) ::
:: HEAP: size=268435456 used=48359280 free=220076176 largest=214892544 -> PASS ::
[heap] source=mailbox ram_mib=960 window=[0x2000000,0x12000000) mib=256 why=rule free_kb=214983 at=desktop
:: HEAP: size=268435456 used=48318968 free=220116488 largest=214892544 -> PASS ::
:: HEAP: size=268435456 used=48285384 free=220150072 largest=214892544 -> PASS ::
```

## QEMU virt (`./arroyo test-arm`)

One run, rc 0; the capture reached its declared tail. virt has no spec, so nothing judged the `[heap]` line there. There is no
`at=desktop` line on virt.

```
[heap] source=uefi ram_mib=968 window=[0x40000000,0x43000000) mib=48 why=held free_kb=49152 at=boot
[frames] pool source=uefi ranges=3 granules=458 mib=916 cut=heap,dtb,gib0,unmapped capped=0
:: FRAMES: src=uefi granules=458 lo=0x43000000 hi=0x7ce00000 runs=bottom-contig pages=top rejoin=1 refuse=1 pagerun=1 zero=1 window=1 free_kb=937984->937984 -> PASS ::
```

## Every use of `HEAP_SIZE`, and what it reads now

`HEAP_SIZE` is the 48 MiB base on aarch64 and 256 MiB on x86. `allocator::heap_size()` (aarch64) is the size the heap was
given. No cap was raised in this step (QUEUE HEAPCAPS). `frames::pick` carries its own list of 256, 128, 64 and 48 MiB.

| Use | Reads | Value on aarch64 |
|---|---|---|
| `allocator.rs` `surfhold::BOUND` | base / 4 | 12 MiB |
| `arch/aarch64/xwin.rs` `IMAGE_CAP` (read by syscall.rs, shell.rs, quarry/live.rs) | base / 4 | 12 MiB |
| `video/text.rs` `FACE_LATE_MAX` | base / 8 | 6 MiB |
| `video/text.rs` glyph cache | base / 128, at least 512 KiB | 512 KiB |
| `arch/aarch64/memory.rs` | base: the first Usable region, on virt and when no window is found | 48 MiB |
| `arch/aarch64/mmu_tegra.rs` `select_heap_region` | base; Orin, not touched | 48 MiB |
| `arch/aarch64/sdmmc_tegra.rs` refmap share, two places | base; Orin, not touched | 48 MiB |
| `arch/x86_64/memory.rs` | x86, not touched | 256 MiB there |

These read the live heap and change by themselves: `video/wincap.rs` (windows and programs), `usermem.rs`, the heap census.

# Round 2: the knob, the probe in QEMU, and the two new reds

The heap now grows only in a build that carries `heapgrow` (LEDGER SR10725): `kernel8-test` and `kernel8-run` set
`UNAOS_HEAPGROW=1`, the card verbs refuse it. (Round 3 added the second condition back: see the end.)

**The gate, red once.** `export UNAOS_HEAPGROW=1` was added to image-line-pi.env and taken out again:

```
RED unaos/scripts/image-line-pi.env:43 a metal image recipe or env file names the knob: export UNAOS_HEAPGROW=1  # plant
GATE-HEAPGROW: files=329 places=13 red=1 -> FAIL
```

## Six runs: is it the bigger heap?

`UNAOS_FBW=1920 UNAOS_FBH=1200 ./arroyo kernel8-test --desk 480`, off (`UNAOS_HEAPGROW=`) and on, in turn, each built from the
same source. RACE counts the `[wc-g]` samples that end `-> RACE-PRESENT` or `-> RACE-BLIT`. Load is the host's, before and after;
other work ran on the host throughout.

| Run | Heap, MiB | `[wc-j] vacate` | `[wc-k]` AT-RISK | `[wc-g]` RACE | Free at desktop, kB | End | Load |
|---|---|---|---|---|---|---|---|
| off1 | 48 held | PASS | red | 1 of 21 | 6730 | stopped: allocation of 4194304 bytes failed | 11.03->12.29 |
| on1 | 256 rule | PASS | red | 0 of 24 | 215367 | full wall | 12.29->4.50 |
| off2 | 48 held | PASS | green | 2 of 24 | 4966 | stopped: allocation of 4194304 bytes failed | 4.50->14.85 |
| on2 | 256 rule | PASS | red | 1 of 24 | 214088 | full wall | 14.85->6.75 |
| off3 | 48 held | PASS | green | 1 of 24 | 6735 | stopped: allocation of 4194304 bytes failed | 6.75->25.91 |
| on3 | 256 rule | PASS | red | 1 of 24 | 215349 | full wall | 25.91->13.11 |

- `[wc-j] vacate` passed in all six. Its one red (round 1) was not seen again in three runs on each side. That does not rule
  out a rare effect of the big heap.
- `[wc-k] … AT-RISK` was red in 3 of 3 runs with the big heap and in 1 of 3 without. In round 1 it was the other way round: red
  on the base, green on the change. Together that is 3 of 4 with it and 2 of 4 without, which shows nothing either way.
- RACE came in all three runs with the 48 MiB heap and in two of three with the 256 MiB heap. It does not need the big heap.
- No spec row was red only with the knob on. Red only with it off: the two `[heap]` rows, which is their job, and in some runs
  `:: OVERLAYS:` and `[wc-h]` UNSTAGED.
- All six are FAIL as whole runs (134 or 135 of 140, and 3 or 4 of 5), with the older reds listed in round 1.
- With 48 MiB the machine stopped in all three runs on a 4,194,304-byte allocation (SR10722). With 256 MiB it never did.
- Round 1 saw `cks_after_us` at eight times `cks_blit_us`. In these six the two are about equal.

```
off1: [heap] source=mailbox ram_mib=960 window=[0x2000000,0x5000000) mib=48 why=held free_kb=49152 at=boot
off1: [wc-j] vacate close_painted=true close_desktop=true (5/5) owner_painted=true owner_desktop=true (5/5) -> PASS close_covered=5 owner_covered=5
off1: [wc-g] win=1 seq=1 own=yes scale=1x app=0x42fe96120f8f26cb blit=0x557c45d20656c983 civac=0x557c45d20656c983 after=0x557c45d20656c983 fbbad=2765/953120 occluded=0 occ=0/0 us=49415 rectscan_us=10222 slow=yes -> RACE-PRESENT
off1: [heap] source=mailbox ram_mib=960 window=[0x2000000,0x5000000) mib=48 why=held free_kb=6730 at=desktop
off1: memory allocation of 4194304 bytes failed
on1: [heap] source=mailbox ram_mib=960 window=[0x2000000,0x12000000) mib=256 why=rule free_kb=262144 at=boot
on1: [wc-j] vacate close_painted=true close_desktop=true (5/5) owner_painted=true owner_desktop=true (5/5) -> PASS close_covered=5 owner_covered=5
on1: [heap] source=mailbox ram_mib=960 window=[0x2000000,0x12000000) mib=256 why=rule free_kb=215367 at=desktop
off2: [heap] source=mailbox ram_mib=960 window=[0x2000000,0x5000000) mib=48 why=held free_kb=49152 at=boot
off2: [wc-j] vacate close_painted=true close_desktop=true (5/5) owner_painted=true owner_desktop=true (5/5) -> PASS close_covered=5 owner_covered=5
off2: [wc-g] win=1 seq=1 own=yes scale=1x app=0x42fe96120f8f26cb blit=0x7724b7b895882eb3 civac=0x7724b7b895882eb3 after=0x7724b7b895882eb3 fbbad=2765/953120 occluded=0 occ=0/0 us=15208 rectscan_us=10222 slow=yes -> RACE-PRESENT
off2: [wc-g] win=3 seq=12 own=yes scale=1x app=0x1a624cc0edcf3ec9 blit=0x9a4fa854515072eb civac=0x9a4fa854515072eb after=0x9a4fa854515072eb fbbad=2038/515200 occluded=0 occ=0/0 us=10915 rectscan_us=7777 slow=yes -> RACE-PRESENT
off2: [heap] source=mailbox ram_mib=960 window=[0x2000000,0x5000000) mib=48 why=held free_kb=4966 at=desktop
off2: memory allocation of 4194304 bytes failed
on2: [heap] source=mailbox ram_mib=960 window=[0x2000000,0x12000000) mib=256 why=rule free_kb=262144 at=boot
on2: [wc-j] vacate close_painted=true close_desktop=true (5/5) owner_painted=true owner_desktop=true (5/5) -> PASS close_covered=5 owner_covered=5
on2: [wc-g] win=1 seq=1 own=yes scale=1x app=0x42fe96120f8f26cb blit=0xc89dd15a72707db2 civac=0xc89dd15a72707db2 after=0xc89dd15a72707db2 fbbad=2765/953120 occluded=0 occ=0/0 us=16940 rectscan_us=10222 slow=yes -> RACE-PRESENT
on2: [heap] source=mailbox ram_mib=960 window=[0x2000000,0x12000000) mib=256 why=rule free_kb=214088 at=desktop
off3: [heap] source=mailbox ram_mib=960 window=[0x2000000,0x5000000) mib=48 why=held free_kb=49152 at=boot
off3: [wc-j] vacate close_painted=true close_desktop=true (5/5) owner_painted=true owner_desktop=true (5/5) -> PASS close_covered=5 owner_covered=5
off3: [wc-g] win=1 seq=1 own=yes scale=1x app=0x42fe96120f8f26cb blit=0xe4b02bfb64245d13 civac=0xe4b02bfb64245d13 after=0xe4b02bfb64245d13 fbbad=2765/953120 occluded=0 occ=0/0 us=21675 rectscan_us=10222 slow=yes -> RACE-PRESENT
off3: [heap] source=mailbox ram_mib=960 window=[0x2000000,0x5000000) mib=48 why=held free_kb=6735 at=desktop
off3: memory allocation of 4194304 bytes failed
on3: [heap] source=mailbox ram_mib=960 window=[0x2000000,0x12000000) mib=256 why=rule free_kb=262144 at=boot
on3: [wc-j] vacate close_painted=true close_desktop=true (5/5) owner_painted=true owner_desktop=true (5/5) -> PASS close_covered=5 owner_covered=5
on3: [wc-g] win=1 seq=1 own=yes scale=1x app=0x42fe96120f8f26cb blit=0xbf05e2aaec20369f civac=0xbf05e2aaec20369f after=0xbf05e2aaec20369f fbbad=2765/953120 occluded=0 occ=0/0 us=26249 rectscan_us=10222 slow=yes -> RACE-PRESENT
on3: [heap] source=mailbox ram_mib=960 window=[0x2000000,0x12000000) mib=256 why=rule free_kb=215349 at=desktop
```

## The probe in QEMU raspi4b

`UNAOS_HEAPPROBE=1 UNAOS_K8_SCRIPT= UNAOS_FBW=1920 UNAOS_FBH=1200 ./arroyo kernel8-test --desk <720, then 660>`. An earlier try with the
typed test on stopped before the readback: `tests textscale` ran the 48 MiB heap dry (SR10722). So the typed test is off here,
and the card image of this knob carries no boot list. The specs are FAIL on these two runs; the `[heap]` rows want 256 MiB.

Unchanged:

```
[heapprobe] image end=0x1860000
[heapprobe] dtb at=0x100 bytes=0x0
[heapprobe] memory entries=0 capped=0
[heapprobe] reserved-memory entries=0 capped=0
[heapprobe] memreserve entries=0 capped=0
[heapprobe] mailbox arm base=0x0 bytes=0x3c000000
[heapprobe] mailbox vc base=0x3c000000 bytes=0x4000000
[heapprobe] framebuffer base=0x3c100000 bytes=0x8ca000
[heap] heapgrow image: the window may pass 48 MiB (a QEMU test build, never a card)
[heap] source=mailbox ram_mib=960 window=[0x2000000,0x5000000) mib=48 why=held free_kb=49152 at=boot
[heapprobe] filled [0x5000000,0x12000000)
[heapprobe] filled bytes=0xd000000 range=[0x2000000,0x12000000); the heap's own 48 MiB is not filled
[frames] pool source=mailbox ranges=1 granules=336 mib=672 cut=low32,l2user,dtb,vc,above3g,low96,heap,probe capped=0
[heap] source=mailbox ram_mib=960 window=[0x2000000,0x5000000) mib=48 why=held free_kb=5714 at=desktop
[heapprobe] soak begins desktop=1 usb=0 net=0; the readback line comes in 60 s
[heapprobe] readback UNCHANGED bytes=0xd000000 soak_s=60 desktop=1 usb=0 net=0 WEAK: no USB device was found and used, no network address was leased
```

With three words written at 0x5400000 when the soak began, by a line that was removed after the run and never committed:

```
[heapprobe] readback CHANGED first=0x5400000 words=3 last=0x5400010 want=0x5779843761b09669 got=0xbad0bad0 bytes=0xd000000 soak_s=60 desktop=1 usb=0 net=0 WEAK: no USB device was found and used, no network address was leased
```

# Round 3: a readback every minute, and the card file

**The probe.** `UNAOS_TESTF=0 UNAOS_HEAPPROBE=1 UNAOS_K8_SCRIPT= UNAOS_FBW=1920 UNAOS_FBH=1200 ./arroyo kernel8-test --desk <720, then
560>`. In both runs a line that was removed afterwards and never committed wrote three words at 0x5400000 after the third
readback. The first run asked `boot::desktop` and waited for the USB controller; the committed code asks `boot::services_up`
and does not wait where no controller came up, so it was run again. Second run:

```
[heapprobe] readback 1 UNCHANGED bytes=0xd000000 since_desktop_s=60 user=1 usb=0 net=0 WEAK: no-usb-device-in-use no-network-lease
[heapprobe] readback 2 UNCHANGED bytes=0xd000000 since_desktop_s=120 user=1 usb=0 net=0 WEAK: no-usb-device-in-use no-network-lease
[heapprobe] readback 3 UNCHANGED bytes=0xd000000 since_desktop_s=180 user=1 usb=0 net=0 WEAK: no-usb-device-in-use no-network-lease
[heapprobe] PLANT three words at 0x5400000
[heapprobe] readback 4 CHANGED first=0x5400000 words=3 at_readback=4 want=0x5779843761b09669 got=0xdead now_words=3 now_last=0x5400010 ours_words=0 bytes=0xd000000 since_desktop_s=240 user=1 usb=0 net=0 WEAK: no-usb-device-in-use no-network-lease
[heapprobe] readback 5 CHANGED first=0x5400000 words=3 at_readback=4 want=0x5779843761b09669 got=0xdead now_words=3 now_last=0x5400010 ours_words=0 bytes=0xd000000 since_desktop_s=300 user=1 usb=0 net=0 WEAK: no-usb-device-in-use no-network-lease
```

The specs are FAIL on these runs (rc 1): their `[heap]` rows want 256 MiB, and the older reds are there. QEMU has no USB
controller, no lease and no data cache, so `usb=1`, `net=1` and `OURS` have not been seen, and the `login` feature is not in
this image, so `user=0` has not either. In the card build that code is compiled and has not run.

**The card file.** `UNAOS_TESTF=0 UNAOS_HEAPPROBE=1 ./arroyo kernel8` with image-line-pi.env, built and never booted, and the same
check run by hand on the test image of the first probe run:

```
card check: UnaOS-pi4-card.img heapgrow=0 heapprobe=2 control=1 -> PASS
card check: UnaOS-pi4-qemu.img heapgrow=1 heapprobe=2 control=1 -> FAIL
```

The copy step of metal.md, pasted, copied the first file and printed STOP for the second.

**The gate, plants on a copy of the tree, one at a time.** Without a plant: PASS.

| Plant | Answer |
|---|---|
| `export UNAOS_HEAPGROW=1` in image-line-pi.env | RED |
| the kernel's `let grows =` without its `cfg!(feature = "heapgrow")` | RED |
| a `build.rs` in the kernel that sets the feature | RED |
| `unaos-kernel/heapgrow` in the bootloader's Cargo.toml | RED |
| `--cfg feature="heapgrow"` in `.cargo/config.toml` | RED |
| `echo x; K8_FEATS="${K8_FEATS},heapgrow"` in `kernel8()` | RED |
| the same after `   # "; ` on another line | RED |
| a second command after the allowed feature line | RED |
| `pick` gives a held board 256 MiB (closing round) | RED |
| one more call of `pick` (closing round) | RED |
| the call of `k8_card_check` replaced by `:` | NO VERDICT (exit 2) |

# Closing round: the card itself in QEMU raspi4b

The runs above were test builds. This is the card file of `UNAOS_TESTF=0 UNAOS_HEAPPROBE=1 ./arroyo kernel8` with
image-line-pi.env at 1920x1200, and the `kernel8.img` of the same build, both copied and booted with `qemu-system-aarch64
-machine raspi4b -kernel … -drive if=sd,…`: not through `kernel8-test`, which adds the features `tests-at-boot` and `census`.
No spec was replayed. The card check on that file is the card's own answer, since it is the card's file:

```
card check: UnaOS-pi4-card.img heapgrow=0 heapprobe=2 control=1 -> PASS
```

An image of `kernel8-test` normally says `heapgrow=1 … -> FAIL`, because that verb arms the big heap; that is what the check is
for. With `UNAOS_HEAPGROW=0` it says PASS as well: the check reads what is in the file, not what the file is called.

```
[heap] source=mailbox ram_mib=960 window=[0x2000000,0x5000000) mib=48 why=held free_kb=3816 at=desktop
[heapprobe] readback 1 UNCHANGED bytes=0xd000000 since_desktop_s=60 usb=0 net=0 WEAK: no-usb-device-in-use no-network-lease
[heapprobe] readback 2 UNCHANGED bytes=0xd000000 since_desktop_s=120 usb=0 net=0 WEAK: no-usb-device-in-use no-network-lease
[heapprobe] readback 3 UNCHANGED bytes=0xd000000 since_desktop_s=180 usb=0 net=0 WEAK: no-usb-device-in-use no-network-lease
```

It went on to `readback 16`, 960 s after the desktop, all UNCHANGED, with no panic, until these lines were read.

**What an earlier boot of the card file changed.** The first card boot (code of 68cce61cf, 23 readbacks, 1,380 s, no panic)
printed `user=0 … WEAK: nobody-logged-in` in every line, and its screen showed the desktop with five windows and no account
form: the Pi's boot never runs the accounts service (pi-queue PILOGINSERVICE). No line on the board could have been without
WEAK. So `user=` is gone from the line, and the lines with `user=1` in round 3 above are from test builds of the older code.

**Free heap at the desktop**, one boot each: 2,080 kB (first card boot), 3,816 kB (second), 5,469 kB (the same card without
`UNAOS_QUARRY`). The board adds the network and USB, which QEMU does not have; whether it fits there has not been seen.

**The card as it will be built** (seat order: without the file manager, `UNAOS_QUARRY=` after image-line-pi.env), booted the same
way. `quarry=` in the card check counts a string only the file manager prints: 6 on the full card, 0 here.

```
card check: UnaOS-pi4-card.img heapgrow=0 heapprobe=2 quarry=0 control=1 -> PASS
[heap] source=mailbox ram_mib=960 window=[0x2000000,0x5000000) mib=48 why=held free_kb=5874 at=desktop
[heapprobe] readback 1 UNCHANGED bytes=0xd000000 since_desktop_s=60 usb=0 net=0 WEAK: no-usb-device-in-use no-network-lease
[heapprobe] readback 2 UNCHANGED bytes=0xd000000 since_desktop_s=120 usb=0 net=0 WEAK: no-usb-device-in-use no-network-lease
[heapprobe] readback 3 UNCHANGED bytes=0xd000000 since_desktop_s=180 usb=0 net=0 WEAK: no-usb-device-in-use no-network-lease
```
