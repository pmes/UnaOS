# SERIALLINELOSS (SR10273) — MEASURE

Design: `exec/scratch/serialloss/DESIGN.md` (189 lines). Code: worktree `exec/serialloss` @ 99a98dab6,
read in place, read-only. Paths below are under `unaos/crates/kernel/src/` unless stated.
Logs: `exec/scratch/kernel8cert/serial-*.log` (awk only).

MEASURE: PASS (with the 11 conditions below; no blocker).

## Answers, hardest first

### Q1 — a masked `_print`: locks, same-core deadlock, recursion, NMI, panic

No same-core deadlock found. Every lock and token on the masked `_print` path is a `try_lock` (or CAS)
with a fallback; the only waits are bounded by `BACKPRESSURE_SPINS` (1 000 000, serial_ring.rs:378).

aarch64 (`arch/aarch64/serial.rs:178-304`):
- `SERIAL_PORT.try_lock` (:242), held only INSIDE `without_interrupts` (:220-290), so an IRQ on the same
  core can never interrupt a holder of it. Contended -> `defer_contended` (:278-281) -> `try_stage`
  (serial_ring.rs:650-688, CAS only). Ring full -> retry, each turn re-tries `SERIAL_PORT`, progress
  comes from the other core that holds it.
- Drainer token: `drain_capped` -> `drain_into` -> `Drainer::take(false)` (serial_ring.rs:3598-3612),
  non-waiting on the capped spelling; returns at once if held.
- Taps after the mask (:298-302): fbcon `print_masked` (video/fbcon.rs:1274-1318, `FBCON.try_lock`
  inside `without_interrupts`, drop counted); `selftest::capture` (selftest.rs:230+, atomic claim,
  `tests::tally` uses `try_lock`, tests.rs:45-49); `boot_ring::capture` (boot_ring.rs:359-385,
  `try_lock`, stage, second `try_lock`, then drop — no spin). Under `desktop_firmware` the route
  present (`route_present_banded`, fbcon.rs:1142+) takes the wm table, but `irq_present_hold`
  (fbcon.rs:3688-3694) holds it from IRQ context, so an ISR hand-off cannot meet an interrupted table
  holder. A masked non-IRQ body that already holds the wm table would self-deadlock on ANY print it makes,
  and does so today on the uncontended path; the hand-off does not change that.
- The LINE_BUSY holder that an IRQ interrupts on the same core is never inside the `SERIAL_PORT`
  region (masked), so the hand-off wins `SERIAL_PORT` and writes; no spin against itself.

x86 (`arch/x86_64/serial.rs:60-242`):
- Masked region (:144-193): `UART_STATE` load, `SERIAL1.try_lock` only while the state is 0, then
  `defer_contended`. Ring full -> `drain_owner` (:268-301) -> `SERIAL1.try_lock`, masked branch
  `drain_fifo` (16 B). `crate::sync::Mutex::try_lock` on x86 claims a lock-registry slot by CAS
  (sync.rs:100-104, 188-192 "ISR/NMI-safe, no heap"); `lockowner::own` is a store (lockowner.rs:67-73).
- Taps (:227-240): fbcon (`try_lock`); FTDI `mirror` (drivers/xhci/ftdi.rs:251-283) `RING.try_lock`,
  then `STAGE.stage`, and if both fail it RETRIES up to `BACKPRESSURE_SPINS` (:255-280) before dropping;
  `selftest::capture`; `flight_recorder::capture` -> boot_ring (no spin).
- The one same-core wait: a masked hand-off that interrupted its own core's UNMASKED `drain_owner`
  (holding `SERIAL1` and the drainer token, :276, :294, which runs inside the interrupted holder's
  LINE_BUSY) with the ring full spins the whole `BACKPRESSURE_SPINS` masked (nobody can drain: the
  holder is the interrupted code), then counts the line in `DROPPED`. The same shape exists in the FTDI
  mirror when the interrupted code holds the FTDI `RING`. Bounded, not a hang; cost not measured
  (Condition 8). This is exactly the case `defer_policy`'s doc names (serial_ring.rs:566-570, above `defer_policy` at :571).

Recursion: `report_losses` writes through the drain's sink, never `serial_println!`
(serial_ring.rs:880-905), so the loss marker cannot re-enter `_print`. The proposed `LOST_TAG`
formatting writes into a stack `BoundedWriter` (serial_ring.rs:1515-1541): no print. Nested prints from
inside `_print` exist (fbcon's ORIN-DEFER census, latched before it prints, fbcon.rs:723); a masked
nested one now forwards instead of parking, bounded by the latch.

NMI: the x86 NMI handler prints nothing (arch/x86_64/interrupts.rs:827-846, "no print"). A masked
print from any fault context takes the same path; worst case is the bounded spin above.
Panic: `emit_src`'s panic branch (serial_line.rs:105-109) and both `_print` hatches (aarch64 :188-196,
x86 :74-84) bypass LINE_BUSY, `SERIAL_PORT`/`SERIAL1` and the drainer token (`Drainer::take` returns
at once in panic mode, serial_ring.rs:3601-3603); untouched by the design.

Answer to "is the fix 'masked callers go to the ring only for that output'": not needed for deadlock.
It is not needed for the UART either (the arch `_print` already stages on contention).

### Q2 — time inside the mask

Per print the hand-off pays what a masked LINE_BUSY winner pays today: on aarch64, if it wins
`SERIAL_PORT`, `drain_capped` (up to 192 B plus the straddling line, serial_ring.rs:257-262) plus its
own line, all at 86.8 us/B behind the mask (arch/aarch64/serial.rs:266), then the taps, also masked
because the caller is; if it loses `SERIAL_PORT` (the common in-the-wild case: the LINE_BUSY holder on
another core is mid-write) it pays one `try_stage` memcpy plus the taps. On x86 it pays a stage, at most
16 B of `drain_fifo` (1.39 ms on a 16550), and the taps.

It is paid by MORE callers: every masked print that used to park now pays its `_print`. In the five
kernel8cert captures that population is `deferred`+`defer_lost` = 110-154 per 300 s run
(serial-control.log: 115+26; serial-wcf.log: 105+39), about 0.4-0.5 per second.

What breaks at what length (by reading): time is CNTVCT-based on aarch64 (arch/aarch64/mod.rs:339-342),
so tick loss does not skew `ms()`. Verdicts that read masked gaps: HID gap stall at 16 ms
(hidstall.rs:58), `STALL_MS`/key queue 50 ms (hidstall.rs:60), lock held-too-long 50 ms (x86 lock
registry, sync.rs:189-192; LINE_BUSY is not a registry lock). The Pi captures already show
`masked_us_max` 17 645 us in QEMU (serial-control.log `[sertx]`), so a synchronous aarch64 hand-off
on metal can already exceed the 16 ms HID bound; the design adds callers, not a longer worst case,
except in the residual spin (Condition 8) and in the fixture (Condition 5).

### Q3 — line-count balance, SERWIT-1, counters others read

- `forward` = one `_print` = one `note_submitted` (aarch64 :179, x86 :65), and every `_print` ends in
  exactly one of emitted / staged (later emitted) / declined / dropped, so
  `SUBMITTED == EMITTED + DECLINED + DROPPED + in_flight` holds. It holds BETTER than today: a parked
  and lost line counted in `SRC_EMIT` (serial_line.rs:123) but never in `SUBMITTED`, so `by_source raw`
  (serial_line.rs:217-223, `sub - (e+u)`) read low by `defer_lost` (raw:154-167 in kernel8cert). After the
  change `raw:` rises by that amount on the same traffic; nothing pins its value
  (x86-default.spec:528 is `raw:\d+`).
- `serial_line::census()` has one outside caller, bootpace.rs:412, reading `.0` only.
- `defer_lost=` is parsed by one row, `unaos/scripts/specs/x86-default.spec:528`, with `defer_lost=\d+`,
  so the meaning change parses. No script or doc reads its value (repo-wide search outside
  docs/dev/evidence; docs/dev/STATUS.tsv:107 quotes a historical line).

### Q4 — whole lines, no mid-line interleave

On the UART: yes. aarch64 writes a line only under `SERIAL_PORT` inside the mask (:242-277) and a
contended hand-off stages one slot; x86 never writes outside the ring + drainer token. The FTDI mirror,
`tste` capture and flight recorder each take one whole call per ring write or stage slot. NOT on the
panel: the fbcon split path takes `FBCON` once per 16-B chunk (fbcon.rs:1392-1430, CHUNK=16 at :1338),
so a hand-off outside LINE_BUSY can paint between two chunks of another core's line (x86 PANEL_CONSOLE
boots, aarch64 `orindefer`). Pre-existing for the unmasked `bypass` (serial_line.rs:144-147).
Condition 9. Unchanged raw writers that can interleave with any `SERIAL_PORT` holder: WEDGE-2
breadcrumbs, the panic hatch, `power_drain`, and the witness fixtures' `drain(draincap_wire)` which writes
raw unmasked without `SERIAL_PORT` (serial_ring.rs:1945-1947, 1973, 2002).

### Q5 — residual loss, stranding, end of run

- Stage then no later print: x86 has `residual_drain` from `mirror_service` (serial_ring.rs:1787,
  3541-3546). aarch64 has none (no-op, :3541-3546). New with this design on aarch64: an UNMASKED
  LINE_BUSY winner can find `SERIAL_PORT` held by a masked hand-off (which holds no LINE_BUSY) and stage
  its own line (aarch64 serial.rs:242, :278). Before the change, `SERIAL_PORT` outside LINE_BUSY was held
  only by raw `_print` callers and `bypass`. So a fixture's last verdict line can now sit in the ring with
  no later print. Census lanes flush it within a second (`census_poll` prints at 1 Hz, serial_line.rs:
  201-210); metal media builds have census off (census.rs:63) and nothing drains it. Condition 7.
- Panic: both hatches drain the ring uncapped first (aarch64 :189, x86 :75). Power-off:
  `power_drain` (serial_ring.rs:789-811). End of a QEMU wall: whatever is staged at kill is gone from
  the capture (same as today).

### Q6 — announcement and red

- `FAULT_PATTERNS='-> FAIL|FAIL ::|FAIL — |PANIC|panicked at |EXCEPTION:'` (unaos/arroyo:5005), used as
  an awk regex (unaos/arroyo:5024): the proposed marker `... last=<tag> -> FAIL ::` matches `-> FAIL` and
  `FAIL ::`; so does the census `-> FAIL ::`. `DEFAULT_FORBIDS = [r"-> FAIL", r"FAIL ::", ...]`
  (unaos/scripts/mbench.py:153): both match. Marker length at u32 maxima with an 8-byte tag:
  17+10+18+10+30+6+8+11+1 = 111 B < `MARKER_LEN` 128 (serial_ring.rs:303).
- Benign pre-existing counts: zero `[serial] dropped` lines in all five kernel8cert captures; every ring
  fixture asserts `lost == 0` on a `DROPPED` delta (serial_ring.rs:1967-2008, 2113-2149, 2254-2279,
  2397-2423, 2671-2739, 3010-3030, 3447-3467). Searched the 200 newest docs/dev/evidence logs: only
  the Jetson `orin27/render13-boot1-comp.log` (192 markers) and `render13-boot2.log` (1) carry it; any
  replay of such a capture now reds, which is the law's intent.
- Spec rows: the x86 rows are aimed at the wrong file. Condition 1.
- The marker can vanish: Condition 2.

### Q7 — the test

Holding LINE_BUSY on its own core, masked, does drive every emit through the hand-off branch, and on
today's code the same body parks 8 and loses 8 (DEFER_SLOTS=8, serial_line.rs:29, :157-170). It does NOT
exercise the in-the-wild shape on aarch64: there the holder is on another core mid-UART-write holding
`SERIAL_PORT`, so the hand-off STAGES; in the fixture nobody holds `SERIAL_PORT`, so each hand-off wins
it and writes synchronously (aarch64 :242-277). The staged branch and the §2 "Order improves" claim are
untested on the Pi lane (on x86 every line stages anyway). Condition 4.
Go-red 2 (masked arm does nothing) is sound: SERLINE `handed=0`, COUNT short, census silent.
Go-red 1 is sound as a red but its stated expectations are wrong in two places. Condition 3.

### Q8 — file and line list; guarded files

Every cited line was read and matches its claim at 99a98dab6 (serial_line.rs :18-22, :29, :37, :38,
:67-73, :94-96, :105-109, :110-121, :125-170, :173-183, :185-195, :201-210, :246, :301; serial_ring.rs
:194, :244-246, :274, :298, :303, :343-345, :378, :521-524, :571-579, :588-620, :628-643, :648-688,
:677-683, :709-710, :880-905, :1515, :3541-3546, :3551-3556, :3598-3612; aarch64 serial.rs :179,
:220-302; x86 serial.rs :65, :124-127, :144-193, :166, :174-182, :204, :216, :226-240; arroyo :5005,
:5427, :6306; tests.rs :66-72; census.rs:63-67; x86-witness.spec:1693; LAWS.md:776-784). Path nit:
`scripts/mbench.py` is `unaos/scripts/mbench.py`. `serial_transport.md` has no line-lock row today (its
table is :38-44): the change adds one. Guarded files (player.rs, keymap.rs, una-abi, xhci/mod.rs,
quartzite, bandy, video/text.rs, audio_core) are not in the change list, and neither is either
`arch/*/serial.rs`; Condition 7 keeps that (it is in serial_ring.rs).

## Conditions

1. **x86 spec rows go in `x86-default.spec`, not `x86-test.spec`.** `x86-test.spec:9-38` forbids a
   REQUIRE there: `x86_test_completion` reads that file on every x86 leg (default, sf, AHCI, selfhost)
   and `settled()` gates on `complete()`, so a REQUIRE/COUNT there pins all legs (it reddened
   `test-fat sf` once). `./arroyo test` replays `x86-default.spec` (arroyo:5562-5577 `x86_pick_capture_spec`,
   `x86_spec_replay` :5766-5790), which already holds the `:: SERIAL:` row at :528. Tail-append the
   REQUIRE SERLINE, COUNT 16 and FORBID `\[serial\] dropped \d+ lines` rows to `x86-default.spec`, and
   correct §3 and §6, which name `x86-test.spec` as the spec `test` replays. pi4-regression.spec is the
   right file for kernel8-test (arroyo:13396-13401).

2. **The marker must always be valid UTF-8 and always end in `-> FAIL ::`.** `report_losses` zeroes
   `DROPPED_PENDING` (serial_ring.rs:881) and then writes the marker only `if let Ok(s) = from_utf8(..)`
   (:899). `tag_key` packs the first 8 raw bytes (serial_line.rs:301-312) with no char-boundary check, so
   a line opening with a multi-byte char cut at byte 8 makes the marker invalid UTF-8 and the loss
   announcement disappears silently. Render the tag from `LOST_TAG` as ASCII graphic bytes only (stop at
   the first 0 byte, any other byte becomes `?`), define the text for `LOST_TAG == 0` (for example
   `last=?`), and keep `-> FAIL ::` the final text so `BoundedWriter` truncation can never cut the verdict
   (111 B worst case measured above against `MARKER_LEN` 128).

3. **Correct the go-red 1 expectations.** (a) `tag_key` on `[serline] fill NN` stops at 8 bytes before the
   `]` (serial_line.rs:305: `i < 8`), so the tag reads `[serline`, not `[serline]`. (b) Go-red 1 calls
   `note_dropped()` (serial_ring.rs:521-524), which does not touch `LOST_TAG` (set only in
   `defer_contended`'s `Lost` arm per §3), so `last=` will not name the fixture. (c) If
   `DEFERRED.fetch_add` stays ahead of the replaced call, `handed=16`, not 0. (d) Another core's drain
   can announce part of the 16 before the rest, so "dropped 16" may come out as two markers. The red
   evidence to record is: a `[serial] dropped <n> lines ... -> FAIL ::` marker, the census `-> FAIL`,
   SERLINE `-> FAIL` on `dropped>0`, the COUNT short, and both verbs non-zero.

4. **The fixture also holds the arch UART lock, so the aarch64 hand-off takes the stage branch.** Across
   the 16 masked emits hold `crate::arch::serial::SERIAL_PORT.try_lock()` (aarch64, `pub` at
   arch/aarch64/serial.rs:144-146) or `SERIAL1.try_lock()` (x86, arch/x86_64/serial.rs:28) as well as
   LINE_BUSY (on `None`, `-> SKIP reason=busy` like the LINE_BUSY CAS). Each hand-off then reaches
   `defer_contended` (aarch64 :278-281) as in the wild. Release both, unmask, and print the verdict,
   whose own `_print` drains them first; the verdict carries `staged=<dSTAGED>` and PASS also needs
   `staged>=16`. Keep N=16 well under `SLOTS`=64: if the ring fills while the fixture holds the UART, its
   own masked caller spins `BACKPRESSURE_SPINS` against its own lock and drops (an honest FAIL, said in a
   comment). Go-red 1 and 2 stand unchanged.

5. **One masked window per line in the fixture, and the bound stated.** Mask, take the locks, emit one
   line, release, unmask: 16 times. Today's body, on aarch64 metal, pays per hand-off `drain_capped`
   (up to 192 B plus one line) plus its own line in ONE masked window: up to about
   16 x (192+68+24) B x 86.8 us = 0.39 s, not the ~33 ms §6 states. With Condition 4 the per-line cost
   is a stage, but the window still spans 16 lines plus taps. `tests serline` is reachable on metal
   through the `tests` verb.

6. **The fixture leaves the ring as it found it.** Under `tests-at-boot` it runs inside
   `mirror_service` via `census_poll` (serial_ring.rs:1774), ahead of DRAINCAP, backpressure, PWRDRAIN,
   S5DRAIN, SINKDRAIN, SERWIRE and SERIALTX on the same poll (:1780-1787); SERIALTX asserts exact
   byte counts over its span and does not pre-drain (:3434-3470). After the verdict print the capped drain
   leaves residue (16 x ~24 B + the verdict > 192 B). End with an uncapped `drain(draincap_wire)`-style
   flush, as DRAINCAP does (:2002-2005), counted into the verdict as `residue=`.

7. **aarch64 `residual_drain` gets its arm, in serial_ring.rs.** Change the aarch64 no-op at
   serial_ring.rs:3541-3546 to: inside `crate::arch::without_interrupts`, if
   `crate::arch::serial::SERIAL_PORT.try_lock()` succeeds, `drain_capped` through the guard
   (`tx_note_bytes` then `guard.write_str`, the shape at arch/aarch64/serial.rs:244-260). Masked, matching
   `_print`, so an IRQ on the same core never meets a holder it interrupted. Arch files stay untouched.
   Reason: this change opens a new window where an unmasked verdict line is staged on aarch64 (Q5) and
   metal media builds run no census to flush it. State the remaining residual in §2: the Jetson never
   calls `mirror_service` (orin-queue SO41), so a staged last line there waits for the next print.

8. **State the masked cost of the residual case in §2/§5.** A masked hand-off that interrupted its own
   core's x86 `drain_owner` (holding `SERIAL1` and the drainer token unmasked, x86 serial.rs:276, :294)
   with the ring full, or its own core's FTDI `RING` holder with the FTDI stage full (ftdi.rs:255-280),
   now spins `BACKPRESSURE_SPINS` turns masked and then drops (counted, announced). Today the same print
   parks in a few cycles. Bounded, not a hang; the per-turn cost (one `without_interrupts`, `try_stage`
   loads, `drain_owner`'s `try_lock` with its lock-registry claim, two `rdtsc`) is not measured, so the
   masked time is somewhere in tens of ms to about 1 s. Add it to §8 as not determined, and name
   `STALL_SPINS_MAX` (serial_ring.rs:386) as the field that would show it.

9. **Narrow the atomicity claim in §2.** "Line atomicity is kept" holds for the UART and for the FTDI,
   `tste` and flight-recorder taps; it does not hold for the fbcon split path (fbcon.rs:1392-1430, one
   `FBCON.try_lock` per 16-B chunk; x86 PANEL_CONSOLE and aarch64 `orindefer`), where a hand-off can now
   paint between two chunks of another core's line. Say so: the glass only, never the wire, and already
   true of `bypass` (serial_line.rs:144-147).

10. **Restate the masked-time comparison in §5.** "Exactly what a masked LINE_BUSY winner pays today" is
    true per print. Add: (a) the payers are now also the former park population, 110-154 prints per
    300 s on the kernel8cert runs; (b) on aarch64 a hand-off that wins `SERIAL_PORT` pays
    `drain_capped` (up to 192 B plus the straddling line) plus its own line behind the mask, while one
    that loses pays a stage; (c) the fbcon tap runs masked for a masked caller (`tap_max fbcon` up to
    1026 us); (d) SERIALTX's `masked_b == 0` / exact `unmasked_b` window (serial_ring.rs:3448-3460) can
    count a concurrent masked hand-off's `drain_fifo` bytes, as it can any masked print today, so its
    flake exposure on the x86 test lane rises in proportion to the added masked prints.

11. **Change list.** Add serial_ring.rs `residual_drain` (Condition 7); replace `x86-test.spec` with
    `x86-default.spec` (Condition 1); `serial_transport.md` gains a line-lock row (its table at :38-44
    has none) plus the new marker text; path `unaos/scripts/mbench.py`.

## Notes (not conditions)

- The census `-> FAIL` line and the SERLINE verdict pass through `selftest::capture`, which calls
  `tests::tally(false)` (selftest.rs:245); the `tests` bookkeeping will count them as failed verdicts.
  The marker itself goes out through the drain sink, not `_print`, so it reaches the UART only (no fbcon,
  `tste`, FTDI or flight-recorder copy). On the rMBP (no 16550) `DROPPED` can move only for lines staged
  before `UART_STATE` resolves, and `discard_staged` does not announce (serial_ring.rs:821-831).
- The SKIP on a failed LINE_BUSY CAS will leave the REQUIRE short (red). Taking LINE_BUSY with an
  `UNMASKED_SPINS`-sized bound after masking keeps that rare on a busy boot.

## Not checked

- No build, no QEMU, no metal: every timing here is arithmetic from the cited constants, not a run.
- The per-turn cost of the backpressure loop on either arch, under TCG or on metal (Condition 8).
- Which call sites print masked on the Pi (design §8); `user:0` in all five captures rules out ring-3
  `SYS_WRITE` as the source there.
- Whether a masked non-IRQ body anywhere prints while holding the wm table, FBCON (by `lock()`), or
  another lock a tap takes with a blocking `lock()` on aarch64 `desktop_firmware` (a pre-existing hazard
  on the uncontended path; not swept).
- aarch64 synchronous exceptions that are not IRQs (`in_irq()` false, exceptions.rs:842-847) reaching
  the routed present while the interrupted code holds the wm table.
- Audio and USB timing tolerances to added masked time (no `audio_core` or xhci budget read).
- Evidence logs older than the 200 newest under docs/dev/evidence for `[serial] dropped`.
- Whether any awk reader outside mbench pairs lines across cores by position (design §8).
