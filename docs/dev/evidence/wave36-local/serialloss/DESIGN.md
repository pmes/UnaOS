# SERIALLINELOSS — DESIGN (LEDGER SR10273)

Evidence copy of `exec/scratch/serialloss/DESIGN.md`, amended by the measure's binding conditions 1-11
(`exec/scratch/reviews/serialloss/CONDITIONS.md`, MEASURE: PASS with conditions). Amended text is marked
`[C<n>]`. Executor notes (what was built, where it differs, and what ran) are §9 at the end.

Base: `exec-serialloss` @ 99a98dab6. Paths are under `unaos/crates/kernel/src/` unless they say otherwise.
Finder's row: QUEUE SERIALLINELOSS (`exec-kernel8cert` a59c3d93d). Rule served: LAWS §5/§6 "The wire may not
lose lines" (LAWS.md:776-784): a lost line is counted AND announced on the wire as `[serial] dropped N lines`.
Owed before the cut: the MEASURE line (LAWS §8, R131).

## 1. What the code does today, and why the masked waiter almost always parks

- `emit_src` formats the whole emit into one 2048-B stack buffer (serial_line.rs:110-121) and hands it to
  `_print` once, inside `LINE_BUSY` (:128-139). The holder keeps `LINE_BUSY` for the whole `forward()`
  (:136): that is the arch `_print` plus its taps, plus, for an unmasked winner, `drain_deferred` (:133-135),
  which forwards up to 8 parked lines while holding the `DEFER` mutex (:173-182).
- aarch64 `_print` writes its own line byte by byte inside `without_interrupts` while holding `SERIAL_PORT`
  (arch/aarch64/serial.rs:220-277), then runs the fbcon, selftest and boot_ring taps (:298-302).
  x86 `_print` stages every line into the lock-free ring (arch/x86_64/serial.rs:144-193), drains it
  unmasked (`drain_owner`, :204, :216), then runs fbcon, FTDI mirror, selftest and flight-recorder taps (:227-240).
- Hold figures from the Pi captures (`[sertx]`, the aarch64 masked region alone, a subset of the
  `LINE_BUSY` hold): `masked_us_mean` 200-692 us per print; `masked_us_max` 1029 us to 372 859 us
  (serial-pisite.log); `tap_max fbcon` up to 1026 us (serial-run1.log). A masked waiter gets
  `MASKED_SPINS`=4096 `spin_loop` turns (serial_line.rs:30, :126), which is far below a 200 us hold, so a
  masked print that meets any holder parks.
- `park` (:157-170) loses the line in two ways: all 8 slots full (:159), or `DEFER.try_lock()` fails (:158),
  which happens whenever an unmasked holder is inside `drain_deferred` (it holds `DEFER` across up to 8
  synchronous `forward`s, :174-181) or another core is parking. Only `DEFER_LOST` moves (:169).
- `DEFER_LOST` reaches the wire only as `defer_lost=` in `census_poll` (:209), whose verdict is the literal
  `-> PASS`. `report_losses` (serial_ring.rs:880-905) announces only the ring's `DROPPED_PENDING`.
- Measured: `deferred=84..115 defer_lost=26..39` per 300 s Pi run (scratch/kernel8cert/serial-*.log,
  last `:: SERIAL:` line of each); in serial-control.log the loss arrives in bursts (8 by line 518, 26 by
  line 2548). The same field reads `defer_lost=28` with `-> PASS` in the 2026-10-13 Pi evidence
  (docs/dev/evidence/pikernel8test-1013/serial-pi.log). The ring itself lost nothing in those runs
  (`ring:0`, zero `[serial] dropped` lines).

## 2. Decision

**The parked line is no longer parked: after `MASKED_SPINS` the masked caller hands its line to
`_print` itself (`forward(line)`), and `DEFER`, `park` and `drain_deferred` are deleted.** `_print` is
already the contended-producer path for masked callers on both arches: on a held UART it stages into the
lock-free ring through the one shared policy `defer_contended` (serial_ring.rs:628-643, called at
arch/aarch64/serial.rs:278-281 and arch/x86_64/serial.rs:189-192), which back-pressures for
`BACKPRESSURE_SPINS` turns and, only past that, counts the line in `DROPPED` and has the next drain announce it.

Why this and not the alternatives:
- **Not a direct `try_stage` from serial_line.** A line staged straight into the ring skips `_print`'s
  taps. On x86 with no 16550 the ring is not the wire: `_print` declines it (arch/x86_64/serial.rs:174-182,
  `discard_staged` :166) and the wire is the FTDI tap (:232). A direct spill would lose every spilled line
  on the rMBP, and every spilled line from fbcon, `tste` capture and the flight recorder on both arches.
  It would also skip `note_submitted` (aarch64 :179, x86 :65) and break SERWIT-1's conservation law
  (`SUBMITTED == EMITTED + DECLINED + DROPPED + in_flight`, serial_ring.rs:244-246).
- **Not a deeper DEFER or a longer masked bound.** A deeper DEFER leaves the `try_lock` loss (:158) against
  a drain that holds `DEFER` for up to 8 UART writes. A masked bound long enough to outwait a 200-700 us
  mean hold (and a 372 ms max) is that much more masked spinning per contended print.
- **Line atomicity is kept.** `LINE_BUSY` exists because a line used to be several `_print` calls; since
  SERIALLOCK M1 an emit is ONE `_print` call with one `&str` (serial_line.rs:12-16, :94-96). One call is
  atomic on the wire on both arches: aarch64 writes it under `SERIAL_PORT` (:242-277) or stages it as one
  slot; x86 stages it as one slot (comment :124-127). The unmasked path already bypasses `LINE_BUSY` on
  the same argument (serial_line.rs:144-147, `bypass=`). `LINE_BUSY` still orders lines whose callers can wait.
  [C9] This holds for the UART and for the FTDI, `tste` and flight-recorder taps. It does NOT hold for the fbcon
  split path (fbcon.rs:1392-1430, one `FBCON.try_lock` per 16-B chunk; x86 PANEL_CONSOLE and aarch64 `orindefer`):
  a hand-off can now paint between two chunks of another core's line. The glass only, never the wire, and already
  true of `bypass`.
- **Order improves.** DEFER was drained only by the next UNMASKED `LINE_BUSY` winner (:133). A staged line is
  drained by the next `_print` of any context, before that print's own line (aarch64 `drain_capped` :260
  then own write :267-274; x86 ring FIFO), so it appears at most one print late instead of an unbounded number.

Memory: no new storage. `DEFER` (8 x 2048 B = 16 KiB BSS, serial_line.rs:67-73) is deleted; the ring is the
existing fixed 64 x 1536 B BSS array (serial_ring.rs:194, :298, :343-345). A hand-off line longer than
`SLOT_LEN` that lands in the ring is truncated, sealed with `TRUNCATION_MARK` and counted (:677-683); the
widest format string in the tree is 1291 B (:274).

**Residual loss case.** A hand-off line can still be lost only inside `_print`'s existing policy: the ring
stays full for `BACKPRESSURE_SPINS` (1 000 000) turns (serial_ring.rs:378, :571-579). That needs the consumer
stalled: e.g. a masked print that interrupted the same core's unmasked x86 `drain_owner` while it holds
`SERIAL1`/the drainer token (serial_ring.rs:3598-3612) with the ring full. It is counted in `DROPPED`, and
after §3 it is announced with `-> FAIL ::`. Not in scope and unchanged: a tap's own drop (fbcon / FTDI /
`tste` try_lock losses, counted in `TapCounters`, `by_source ring:`).
[C7] A line staged with no later print: an unmasked `LINE_BUSY` winner on aarch64 can now find `SERIAL_PORT` held by a
masked hand-off and stage its own line. aarch64 `residual_drain` (serial_ring.rs:3541-3546, a no-op at the base)
gets an arm: masked, `SERIAL_PORT.try_lock`, one `drain_capped` through the guard. Remaining residual: the Jetson
never calls `mirror_service` (orin-queue SO41), so a staged last line there waits for the next print.
[C8] Masked cost of the residual case: a masked hand-off that interrupted its own core's x86 `drain_owner` (holding
`SERIAL1` and the drainer token unmasked, x86 serial.rs:276, :294) with the ring full, or its own core's FTDI `RING`
holder with the FTDI stage full (ftdi.rs:255-280), now spins `BACKPRESSURE_SPINS` turns masked and then drops
(counted, announced). Before, the same print parked in a few cycles. Bounded, not a hang; the per-turn cost is not
measured, so the masked time is somewhere in tens of ms to about 1 s (§8).

## 3. Announcement and census

- One loss ledger, the ring's: `serial_ring::DROPPED`. serial_line keeps no loss counter of its own after
  the change (it has no loss path left). `report_losses` (serial_ring.rs:880-905) is the announcer, as
  LAWS.md:780 names it. Its marker gains the lost line's tag and a verdict when `dropped > 0`:
  `[serial] dropped <n> lines, truncated <t> (staging ring full, depth 64) last=<tag> -> FAIL ::`
  (truncation-only markers keep today's text: a truncated line is on the wire, sealed). Under 128 B
  (`MARKER_LEN`, :303) at u32 maxima. It is emitted by the next drain on either arch, inside that holder's
  `_print`; on aarch64 that holder may be masked, which costs one ~110 B write, the same as any line.
- Tag: `defer_contended`'s `Lost` arm (:631-635) formats the first 16 bytes of `args` into a stack
  `BoundedWriter` (:1515), packs it with `serial_line::tag_key` (serial_line.rs:301, made `pub(crate)`), and
  stores it in a new `static LOST_TAG: AtomicU64` (last writer wins). No allocation, no lock.
- `:: SERIAL:` (serial_line.rs:201-210): `defer_lost=` prints `serial_ring::DROPPED` (cumulative; the field
  name is kept so x86-default.spec:528's regex still parses) and the verdict is `-> FAIL` when it rose since
  the previous census line (`static LOST_SEEN: AtomicU64`, starts at 0, so a loss before `census start` is
  reported by the first census). `deferred=` now counts masked hand-offs (`DEFERRED`, :37, re-documented).
- Who reds it: `-> FAIL ::` matches `FAULT_PATTERNS` (unaos/arroyo:5005: `-> FAIL|FAIL ::`) in
  `scan_serial_faults` for `test` (:6306) and `test-arm` (:5427), and mbench's `DEFAULT_FORBIDS`
  (unaos/scripts/mbench.py:153) in every replayed spec: `kernel8-test` (pi4-regression.spec) and `test`
  ([C1] x86-default.spec, arroyo `x86_pick_capture_spec` / `x86_spec_replay`; x86-test.spec is read on every x86
  leg and forbids REQUIRE/COUNT rows). Named rows added (tail-append, §6): `FORBID \[serial\] dropped \d+ lines` in
  pi4-regression.spec and x86-default.spec (x86-witness.spec:1693 already has it for metal).
- Existing runs: all five kernel8cert captures and the 2026-10-13 Pi capture carry `defer_lost=[1-9]` under
  `-> PASS`; nothing in any spec or scan keyed on that field's value, so a run whose only fault was a lost
  line scored on its other rows alone (a lost REQUIRE line red, a lost FAIL line green). Whether any such
  run was recorded as complete: not determined (§7). Census is off on media builds
  (census.rs:67, `census start`), so on metal the marker in `report_losses` is what reaches a reader.

## 4. Ordering

- mbench has no order directive (kinds COMPLETE/REQUIRE/COUNT/PENDING/OPTIONAL/FORBID, scripts/mbench.py:155);
  COMPLETE is "every REQUIRE and COUNT landed" (LAWS §5), so a line one print late still scores.
  `ladder_tail_check` asks for the last rung's marker, which is printed unmasked by the ladder's own task.
  Cross-core order of independent lines was never guaranteed (SMP scheduling). No mark is added to a late
  line: the ring keeps submission order among staged lines, and adding text would break tag-keyed awk reads.
  An `awk` read that pairs two lines across cores by position (if any exists) is not covered by this
  statement; none was found in mbench.

## 5. Masked-path discipline (Q4)

- No new lock. `DEFER` (a mutex taken by `try_lock` in the masked path, :158) is removed. The hand-off calls
  `_print`, whose masked path takes only `try_lock`s (`SERIAL_PORT`/`SERIAL1`, the drainer token) and
  lock-free CAS (`try_stage`, :650-688, documented safe from a masked or fault context at :648-649); its taps
  are `try_lock`-only and documented safe masked (aarch64 :299-302; x86 :226-240). Its only wait is the
  existing bounded `BACKPRESSURE_SPINS` retry.
- Masked-time cost, stated: a masked hand-off now pays its own `_print` instead of a memcpy: typically a
  stage plus taps (`tap_max fbcon` 14-1026 us on the Pi runs); if it wins `SERIAL_PORT` on aarch64 it writes
  synchronously inside the mask, 86.8 us/B on metal, exactly what a masked `LINE_BUSY` winner pays today.
  [C10] Per print, that is. (a) The payers are now also the former park population, 110-154 prints per 300 s on the
  kernel8cert runs. (b) On aarch64 a hand-off that wins `SERIAL_PORT` pays `drain_capped` (up to 192 B plus the
  straddling line) plus its own line behind the mask; one that loses pays a stage. (c) The fbcon tap runs masked for
  a masked caller (`tap_max fbcon` up to 1026 us). (d) SERIALTX's `masked_b == 0` / exact `unmasked_b` window
  (serial_ring.rs:3448-3460) can count a concurrent masked hand-off's `drain_fifo` bytes, as it can any masked print
  today, so its flake exposure on the x86 test lane rises in proportion to the added masked prints.
  [C8] The residual case in §2 spins `BACKPRESSURE_SPINS` masked; not measured.
- No allocation: the line is the existing stack buffer; tag packing is a 16-B stack array.
- Panic: `emit_src`'s panic branch (:105-109) and both `_print` panic hatches are untouched. NMI or fault
  prints take the same masked path as any masked print; their worst case is the residual case in §2.

## 6. Tests

- **Fixture `tests serline`** (serial_line.rs tail, registered by a one-shot `serline_arm()` as the first
  statement of `census_poll`, ahead of its census gate, the `serwit2_arm` pattern at serial_ring.rs:3551-3556;
  under `tests-at-boot` `register` runs it at once, tests.rs:66-72). Body: snapshot `DEFERRED`,
  `serial_ring::SUBMITTED`, `serial_ring::DROPPED`; inside `arch::without_interrupts`, take `LINE_BUSY`
  (bounded CAS; on failure print `-> SKIP reason=busy`), emit N=16 lines `[serline] fill NN` (twice the old
  8 slots), store `LINE_BUSY=false`; then
  print `:: SERLINE: masked=16 handed=<dDEFERRED> sub=<dSUBMITTED> dropped=<dDROPPED> -> PASS|FAIL ::`,
  PASS iff `handed>=16 && sub>=16 && dropped==0`.
  [C4] Across each masked emit the fixture also holds the arch UART lock (`SERIAL_PORT` aarch64, `SERIAL1` x86;
  `-> SKIP reason=busy` if it stays contended), so each hand-off reaches `defer_contended` and stages, the in-the-wild
  aarch64 shape. After release and unmask an unmasked print drains them. The verdict carries `staged=<dSTAGED>` and
  PASS also needs `staged>=16`. N=16 stays well under `SLOTS`=64: a ring that filled under the fixture's UART lock
  would make its own masked caller spin `BACKPRESSURE_SPINS` and drop (an honest FAIL).
  [C5] One masked window per line: mask, take the locks, emit one line, release, unmask, 16 times. The old one-window
  body would have cost up to 16 x (192+68+24) B x 86.8 us = 0.39 s masked on aarch64 metal, not ~33 ms. `tests serline`
  is reachable on metal through the `tests` verb.
  [C6] The fixture leaves the ring as it found it: an uncapped flush (`drain` through the raw UART writer, as DRAINCAP)
  ends it, counted into the verdict as `residue=`. Each emit meets a held `LINE_BUSY` with IRQs masked, so
  every one takes the hand-off path. On today's code the same body parks 8 and loses 8.
- **Wire rows** (tail-append): pi4-regression.spec and [C1] x86-default.spec each get
  `REQUIRE :: SERLINE: masked=16 handed=\d+ sub=\d+ staged=\d+ dropped=0 residue=\d+ -> PASS ::`, `COUNT 16 \[serline\] fill \d+`
  (the wire count of the 16 lines; the in-kernel `sub` can be inflated by other cores, the COUNT cannot),
  and `FORBID \[serial\] dropped \d+ lines`.
- **Go-red 1 (restore the drop, counted):** replace the hand-off in `emit_src`'s masked arm with
  `crate::serial_ring::note_dropped()`. [C3] Expected: one or more `[serial] dropped <n> lines ... -> FAIL ::` markers
  (another core's drain can announce part of the 16 first), `last=?` or another emitter's tag (`note_dropped` does
  not set `LOST_TAG`; `tag_key` would read `[serline`, 8 bytes, not `[serline]`), `:: SERIAL: ... -> FAIL ::`,
  SERLINE `handed=16 ... -> FAIL` (`DEFERRED.fetch_add` stays ahead of the replaced call; `staged` and `dropped>0`
  fail it), the COUNT short; the verb non-zero. **Go-red 2 (restore the silent drop):** the masked arm does nothing (today's
  `DEFER_LOST`-only shape). Expected: SERLINE FAIL (`handed=0`) and the COUNT row short; this is the case
  the census cannot see, which is why the fixture and the COUNT exist.
- **Lanes, once each:** `UNAOS_QEMU_FULL=1 ./arroyo kernel8-test 300` (aarch64, pi seat) and
  `UNAOS_QEMU_FULL=1 ./arroyo test 300` (x86); read with `awk 'index($0,":: SERLINE:")'`,
  `awk 'index($0,"[serial] dropped")'` and the last `:: SERIAL:` line (`defer_lost=0`). Plus
  `./arroyo check` (both arches; serial_ring's const truth tables at :588-620 are untouched).

## 7. Change list

| File | Lines | Change |
|---|---|---|
| serial_line.rs | :18-22 | module doc: masked callers hand off to `_print`; no DEFER |
| serial_line.rs | :29, :38, :67-73 | delete `DEFER_SLOTS`, `DEFER_LOST`, `Deferred`/`DEFER` |
| serial_line.rs | :37 | `DEFERRED` re-documented: masked hand-offs |
| serial_line.rs | :133-135 | delete the `drain_deferred()` call |
| serial_line.rs | :142-143 | `park(line)` -> `DEFERRED.fetch_add(1); forward(line);` |
| serial_line.rs | :157-183 | delete `park`, `drain_deferred` |
| serial_line.rs | :185-195 | `census()` 5th field = `serial_ring::DROPPED` (sole caller bootpace.rs:412 reads `.0`) |
| serial_line.rs | :201-210 | `serline_arm()`; `LOST_SEEN` delta -> `-> FAIL` |
| serial_line.rs | :301 | `tag_key` -> `pub(crate)` |
| serial_line.rs | tail | `serline_selftest`, `serline_arm` |
| serial_ring.rs | :631-635 | `Lost` arm stores `LOST_TAG` |
| serial_ring.rs | :894-898 | marker: `last=<tag> -> FAIL ::` when `dropped > 0` |
| serial_ring.rs | tail | `static LOST_TAG` (tail-append, the file's line-neutral convention, :709-710) |
| serial_ring.rs | :3541-3546 | [C7] aarch64 `residual_drain` arm |
| unaos/scripts/specs/pi4-regression.spec, [C1] x86-default.spec | tail | §6 rows |
| docs/dev/OS/02_KERNEL_CORE/serial_transport.md | loss table (:38-44) | [C11] a new line-lock row (none existed) and the marker text |
| docs/dev/LEDGER.md, docs/dev/QUEUE.md | SR10273 row; SERIALLINELOSS -> done |

Guarded files: none touched (player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs,
audio_core). `arch/*/serial.rs` are not touched either. serial_line.rs line deletions move `panic::Location`s
below them in the knob-off image; this is unconditional code, so the proof is the lane replay, not `knoboff`
(LAWS §5, rmbp 2026-09-22).

## 8. Not determined by reading

- Which call sites print with IRQs masked on the Pi, and which holder held `LINE_BUSY` at each loss: the
  logs name neither (lost lines are absent). Code-level candidates: exception and IRQ handlers, any
  `without_interrupts` body, ring-3 `SYS_WRITE` (`emit_user`, documented IF-masked at serial_line.rs:246).
- `MASKED_SPINS` in microseconds under QEMU TCG, and whether the 372 ms `masked_us_max` is host
  preemption of a vCPU or guest work.
- Whether any past run with `defer_lost>0` was recorded as a complete/green landing.
- [C8] The per-turn cost of the `BACKPRESSURE_SPINS` loop when a masked hand-off spins against its own core's
  `drain_owner` / FTDI `RING` holder; `STALL_SPINS_MAX` (serial_ring.rs:386) is the field that would show it.
- Whether an `awk` reader outside mbench pairs lines across cores by position.
- The Jetson never calls `mirror_service` (orin-queue SO41), so `serline` and the census do not run there;
  its losses surface only through the `report_losses` marker.

## 9. Executor notes (exec-serialloss)

Commits: 3cd79489f (serial_line), b409204fd (serial_ring), e5c5848fc (specs), 8c786243d (serial_transport.md),
then this record. Base 99a98dab6.

Built as designed, with the conditions, and these differences:
- The fixture empties the ring FIRST as well (uncapped `drain` through the raw UART writer, as DRAINCAP does), so
  the 16 stages start on an empty ring; the condition-6 flush ends it.
- Conditions 4 and 6 both place a print at the end: one drains through `_print`, the other counts `residue=` into
  the verdict. Both are kept by one extra unmasked line, `[serline] released: <n> masked lines handed off, <n>
  staged`, whose own `_print` drains the staged fill (capped); then the uncapped flush (`residue=`); then the verdict.
  The Pi capture shows the capped drain working: fills 00-10 come out ahead of the `released` line, 11-15 after it.
- x86 with no 16550 prints `:: SERLINE: masked=0 -> SKIP reason=no-uart ... ::` (`_print` declines every line there,
  so nothing can stage).
- The verdict carries `staged=` and `residue=`; the REQUIRE rows match them.
- The marker's tag is recorded by `note_lost_tag` (serial_ring.rs tail) from `defer_contended`'s Lost arm.
- `FORBID \[serial\] dropped \d+ lines` also matches a truncation-only marker (`dropped 0 lines, truncated <t>`).
  Kept as the design and the conditions wrote it, and a ring-truncation-only marker reds the lane BY DESIGN: the line
  on the wire is cut, and a cut verdict line breaks a tally as badly as a lost one (serial_ring.rs `SLOT_LEN` note).
  (Corrected after review REVIEW-7966268c9 condition 2: x86-default.spec's `trunc=0` does NOT cover this. That field
  is serial_line's `TRUNC`, the `Buf` cut at `LINE_MAX` 2048; the marker's `truncated` is the ring's `TRUNCATED`, the
  stage cut at `SLOT_LEN` 1536. A 1537-2047-B line staged under contention gives `[serial] dropped 0 lines,
  truncated 1 ...` with `trunc=0` still true, and the FORBID reds that lane although nothing was lost.)
- aarch64 tear exposure of the fixture's two flushes (review condition 3). Both `drain(raw_write_str)` calls (the
  pre-drain and the `residue=` flush) run unmasked and hold the drainer token but not `SERIAL_PORT`. On aarch64 another
  core's `_print` writes its own line under `SERIAL_PORT` without the drainer token (arch/aarch64/serial.rs:242-274),
  so bytes from a flush and that line can interleave on the wire. DRAINCAP, SERWIRE, PWRDRAIN and SERWIT-1B's
  `draincap_wire` already carry the same exposure on every aarch64 witness boot. x86 is not exposed: every UART
  write there holds the drainer token. The Pi capture shows no tear near SERLINE. No code change is made here; a
  later arc can route all fixture flushes through a `SERIAL_PORT`-guarded sink.

Runs (excerpts in runs.txt beside this file; full logs in exec/scratch/serialloss/logs/):
- x86, `UNAOS_QEMU_FULL=1 ./arroyo test 300` at e5c5848fc: completion=complete, wall 339.4 s. SERLINE PASS, 16
  fills, 0 markers, 170 census lines with defer_lost 0 throughout. rc=1 from the six base reds alone (VERDICTS,
  HELPVERB, TSTE vfsroute.refuse, X86BIND, zeolite, TESTF). The verb returns at its fault scan before the spec
  replay, so x86-default.spec was replayed by hand (`mbench.py --replay`): 20/33. The SERLINE, COUNT and FORBID rows
  are met. The 13 misses are storage families absent after X86BIND's no-volume red, plus TPDRAG/TPFRAME, whose lines
  are present with values off their pins.
- Pi: `./arroyo kernel8-test 300` built kernel8.img and then stopped red at banner-cert (tests-at-boot and census
  MISSING), the known base fault. The image was booted by hand:
  `timeout 300 qemu-system-aarch64 -machine raspi4b -kernel kernel8.img -serial file:serial-pi.log -serial null
  -display none`. That command attaches no SD image, unlike the lane, which uses `if=sd`. SERLINE PASS
  (handed=16 staged=16 dropped=0 residue=5), 16 fills, 0 markers. 299 census lines, defer_lost 0 throughout,
  last `deferred=56`. So 40 masked hand-offs outside the fixture, every one delivered. Before the change the
  kernel8cert captures read deferred=84..115 and defer_lost=26..39. Hand replay of pi4-regression.spec: 77/130.
  The misses are the SD-backed families, which print `no SD card found — skipped` / `NoStorage` on this boot, plus
  chrome-truth x2 (base), BANDY-STAMP FAIL, and `[wc-b] rollup` (no rollup line printed; six per-window `[wc-b]`
  lines are present). With 0 markers and `defer_lost=0` on every census line, none of these is a line lost by the
  transport. This run is not the lane's battery and is not compared row for row with the Pi base list.
- Go-red 1 (the masked arm calls `serial_ring::note_dropped()` instead of `forward`): wire
  `[serial] dropped 16 lines, truncated 0 (staging ring full, depth 64) last=? -> FAIL ::`,
  `:: SERLINE: masked=16 handed=16 sub=0 staged=0 dropped=16 residue=0 -> FAIL ::`, census `defer_lost=16 ... -> FAIL`,
  COUNT 0, rc=1. PWRDRAIN also went red, but not because of the change (corrected after review
  REVIEW-7966268c9 condition 1). The loss marker (88 B, serial-gored1.log:785) came before the PWRDRAIN fill, and
  PWRDRAIN's own pre-drain cleared it. The 81-B extra line in `lines=65 bytes=4433` is a foreign `[lock] held-too-long
  ... released=1` (:985) staged by another core during the fill; the `lines`/`bytes` clauses are `>=` and passed. The
  failing clause is `residue=13`: thirteen lines from the concurrent `tests lockreg` tasks (:987-999) were staged
  between `power_drain` and the residue drain. That is a concurrency flake of PWRDRAIN's strict `residue == 0`,
  filed as QUEUE PWRDRAINRESIDUE.
- Go-red 2 (the masked arm does nothing): `:: SERLINE: masked=16 handed=0 sub=0 staged=0 dropped=0 residue=0 -> FAIL ::`,
  COUNT 0, census `defer_lost=0 ... -> PASS` and no marker (the case only the fixture and the COUNT can see), rc=1.
- Type-checks (cargo check, JOBS=4): x86 witness+tests-at-boot+census, x86 plain, aarch64 baremetal+skip_xhci+
  witness+tests-at-boot+census, aarch64 baremetal+skip_xhci+logts, aarch64 plain: all rc=0.
  `line-neutral.sh 99a98dab6`: moved-above-panic=0.

Not run: a whole `./arroyo check`; the lane's own SD-attached Pi boot (blocked by banner-cert at this base); metal.
