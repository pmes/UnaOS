# HEAPSIZE step 1 — what was run and what it printed (LEDGER SR10720)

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
