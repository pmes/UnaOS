# x86-fat.spec — the x86 U-chain over the sf FAT image.
#   QEMU gate:  UNAOS_FATIMG=sf ./arroyo test 150   → unaos/target/serial.log
#   (the battery's "x86 test-fat sf 300" step asserts the same chain)
#
# Default (irqstorage knob-OFF) build: 22 `-> PASS` verdicts, no MISSION line
# (the sf fixture path skips the storage demo banner). The knob-ON build adds
# the STOR-1 lines — OPTIONAL below so both builds pass this spec.

# --- the aggregate: 22 fixture verdicts --------------------------------------------
COUNT 22 -> PASS

# --- ring-3 bring-up + fault plumbing ----------------------------------------------
REQUIRE U2-0c: self-NMI taken on IST -> PASS
REQUIRE U2-0c: canonical-rcx guard refuses
REQUIRE U1a: user exited ok
REQUIRE U1b: fault isolation.*-> PASS
REQUIRE U2-0a: TF\+SYSCALL survived -> PASS
REQUIRE U3: per-process CR3 isolation
REQUIRE U3.5: ring-3 preemption.*-> PASS
REQUIRE U2: loaded program exited ok -> PASS

# --- the capability chain ----------------------------------------------------------
REQUIRE U4x: x86 process model.*-> PASS
REQUIRE U5x: x86 capabilities.*-> PASS
REQUIRE U6x: x86 general object table.*-> PASS
REQUIRE U6bx: x86 real File handles.*-> PASS
REQUIRE U7x: cross-process transfer.*-> PASS
REQUIRE U8x: revocation trees.*-> PASS

# --- the FAT write/lifecycle chain -------------------------------------------------
REQUIRE U9x: real File writes.*-> PASS
REQUIRE U10: file growth.*-> PASS
REQUIRE U10c: file create.*-> PASS
REQUIRE U10d: file delete.*-> PASS
REQUIRE U11x: open-file lifecycle.*-> PASS
REQUIRE U11m2:.*-> PASS
REQUIRE U6gx: UnaFS owner/grants.*-> PASS

# --- STOR-1 knob-ON (irqstorage) lines: present only on that build ------------------
OPTIONAL bx-blockreq: PASS
OPTIONAL S3: synchronous write-through.*-> PASS

# --- forbidden: any CPL-0 fault diagnostic (defaults -> FAIL / FAIL :: / PANIC are
# --- always on; ring-3 intentional faults print nothing — verified on a clean run) --
FORBID EXCEPTION:

# --- STOR-1 S5 shared-backing witness (knob-ON only — the default sf run is knob-OFF, so
# --- OPTIONAL here; a dedicated knob-on spec is a ledgered tooling candidate. Knob-on FAT
# --- ideal PASS count = 25 incl. S5; the S5 FAIL text evades arroyo's detector, so witness
# --- PRESENCE is the real gate on knob-on runs — seat fold at the S5 merge, 2026-07-11) ----
OPTIONAL S5: cross-process read serves LIVE shared backing

# --- STOR-1 knob-ON uncounted witnesses (S4-mf2 / S4-race / S6-witness / S7-openany): they use
# --- the `— witness OK ::` idiom (NOT `-> PASS`), so they do NOT add to the COUNT above and the
# --- default FORBIDs (`-> FAIL`, `FAIL ::`, `PANIC`) do NOT catch their `FAIL — …` failure text.
# --- So on knob-on runs, PRESENCE (OPTIONAL) + an explicit per-witness FORBID on the FAIL variant
# --- is the gate. Knob-off the sf run omits them entirely, so all stay silent — both builds pass.
# --- (S7 = STOR-1 S7: an open of an arbitrary on-disk file, off the pre-stage set — 2026-07-12.) --
OPTIONAL S4-mf2: RW open of staged code
OPTIONAL S4-race
OPTIONAL S6-witness: NAMESPACE cross-core RMW
OPTIONAL S7-openany: a non-staged on-disk file
# --- (S8 = STOR-1 S8: a RW open of an arbitrary on-disk file overwrites live, overwrite-only — 2026-07-15.) --
OPTIONAL S8-write: a non-staged on-disk file
# --- (S9 = STOR-1 S9: a RW dynamic on-disk file GROWS past EOF live, bounded per-write/per-file — 2026-07-16.) --
OPTIONAL S9-grow: a dynamic on-disk file
FORBID S4-mf2 FAIL
FORBID S4-race FAIL
FORBID S6-witness FAIL
FORBID S7-openany FAIL
FORBID S8-write FAIL
FORBID S9-grow FAIL

# --- DMG-REFUSE: the SYS_WIN_PRESENT_ROWS(33) refusal arms (-EBADF / -EACCES / -EINVAL), 2026-08-04.
# --- REQUIRE, not OPTIONAL: this witness is headless-complete — two inline ring-3 blobs, no block
# --- device and no panel — so it runs on EVERY x86 QEMU boot, and its ABSENCE is a gate failure. That
# --- is deliberate: a FORBID alone cannot catch silence, and a witness that can vanish quietly is the
# --- exact defect that made the storage witnesses above untrustworthy. Uses the `— witness OK ::`
# --- idiom, so it does NOT add to the `COUNT 22 -> PASS` above.
# --- The third line is the loud-absence rule: every skip path in the launcher prints `NOT RUN`, and a
# --- skip must fail the gate rather than pass it silently.
# --- VERIFICATION PROVENANCE, stated because it is NOT complete: these three lines were proven against
# --- a real capture with `mbench --replay` (green log -> exit 0; a deliberately-reddened log -> exit 1,
# --- caught by the FORBID), but on the `./arroyo test` path, NOT `test-fat` — this host has no `mtools`,
# --- so `make-fat-img.sh` aborts at `mcopy` before QEMU ever starts. The REQUIRE is sound by
# --- construction (same kernel, same `witness` build; the launcher chains off `winx7_launcher` inside
# --- `u8x_launcher`, which does NOT gate on a block device, so the FAT path runs a SUPERSET of the
# --- chain) — but it has not been executed on this exact gate. First runner of `test-fat sf`: if this
# --- line is the only red, suspect this note before suspecting the kernel.
REQUIRE DMG-REFUSE:.*19/19 probes.*witness OK
FORBID DMG-REFUSE FAIL
FORBID DMG-REFUSE:.*NOT RUN

# --- GR18 WXN-x86 / WXAUDIT: THE KNOB-INDEPENDENT HALF OF THE GR18 WITNESS ROUND ---------------
# --- x86-witness.spec IS THE MASTER COPY of the eight directives below, and of the reasoning
# --- behind each one (why the two WXN terminals earn their lines when the REQUIRE already
# --- excludes them; why the WXAUDIT REQUIRE names its fields in ORIGINAL ORDER and stops at
# --- `l3=`; why WXAUDIT-NXE gets no FORBID; why `LEAF NX-ONLY` is deliberately NOT widened into
# --- the FBWC pattern yet). THE PATTERNS HERE ARE BYTE-IDENTICAL TO THAT FILE'S AND EDITS MUST BE
# --- PAIRED — a regex that drifts between the two reads as "the metal gate and the QEMU gate
# --- disagree about the map", which is the one thing this block exists to make impossible.
# --- WHY THEY BELONG IN THIS FILE, which is the whole justification for the duplication. Every
# --- other GR18 wire is knob-gated — SMC needs `UNAOS_SMC`, `[wc-g] paygo` needs `UNAOS_WCG_PAYGO`,
# --- M8/igpu-blt need their own knobs — and x86-witness.spec's SCOPE says outright that it asserts
# --- a paygo-armed, logts-prefixed, witness-armed boot AND NOTHING ELSE. These four wires are the
# --- exception: `wxn_pdpt_sweep` (memory.rs) and `wx_audit_report` (memory.rs) are called
# --- UNCONDITIONALLY from `arch::init` (arch/x86_64/mod.rs:46 and :50 — no `#[cfg]` on either the
# --- functions or the call sites), and `wxn_nxe_report` (smp.rs:108) is called from `start_aps` on
# --- EVERY exit path including the two uniprocessor ones. So a DEFAULT x86 build prints all four,
# --- and until now the only spec in the tree that read any of them was one that a default build
# --- cannot satisfy. That is a coverage hole shaped exactly like §10h's: the instrument is on every
# --- boot and nothing goes red when it stops printing.
# --- MINIMUM BUILD GENERATION — `32724cb4` (2026-08-06). These lines do not exist on an image built
# --- before it (`a0a2d163` introduced the sweep and `WXAUDIT-NXE`; `32724cb4` added the `-> VACUOUS`
# --- verdict, the WXAUDIT `l1/l2/l3` histogram and `WXN-FBWC`), so a replay of an older capture reds
# --- them because the kernel could not print them, not because the boot was sick. This is a SECOND
# --- scope axis on this file, orthogonal to the irqstorage knob split above.
# --- VERIFICATION PROVENANCE, and it is stronger than the DMG-REFUSE note above rather than weaker.
# --- All eight were replayed green against TWO metal rMBP captures (bootW / bootX, 2026-08-06) and
# --- against a real x86 QEMU capture from THIS host — a `./arroyo test` run, kept as
# --- `~/unaos-bench/scratch/qemu-x86-gr18.log` because `unaos/target/serial.log` is overwritten by
# --- the next run (`:: WXN-x86: … wp=1 -> SWEPT ::`, `l1=0 l2=524281 l3=3584`, `cores=6 nxe=6 … -> PASS ::`,
# --- `fb=0x80000000 lvl=2 … -> LEAF BIT-IDENTICAL ::`). The `test-fat sf` variant is still unproven
# --- HERE for the same `mtools` reason, but the construction argument is far tighter than
# --- DMG-REFUSE's: these four lines are emitted from `arch::init`, BEFORE the framebuffer fixture
# --- chain, before `u8x_launcher`, before any block device exists. The FAT image cannot reach them.
# --- Note on the COUNT above: `WXAUDIT-NXE`'s and `WXAUDIT-0`'s verdicts both end `-> PASS`, so they
# --- do add to the `COUNT 22 -> PASS` tally — harmless, because mbench COUNT is `>= n`, never `== n`.
REQUIRE :: WXN-x86: ehdr=0x[0-9A-F]+ img=\[0x[0-9A-F]+,0x[0-9A-F]+\) .*pdpt_seen=[0-9]+ nx_set=[0-9]+ .*residue_leaves=[0-9]+ .*wp=[0-9]+ -> SWEPT ::
FORBID :: WXN-x86: .*-> VACUOUS ::
FORBID :: WXN-x86: .*-> REFUSED
REQUIRE :: WXAUDIT x86: leaves=[0-9]+ user=[0-9]+ user_WX=[0-9]+ kern_WX=[0-9]+ \([0-9]+ MiB\) tables=[0-9]+ nxe=[0-9]+ walk=[0-9]+kcyc l1=[0-9]+ l2=[0-9]+ l3=[0-9]+
FORBID :: WXAUDIT x86: .* TRUNCATED ::
REQUIRE :: WXAUDIT-NXE: cores=[0-9]+ nxe=[0-9]+ nxe_mask=0x[0-9A-F]+ wp=[0-9]+ wp_mask=0x[0-9A-F]+ -> PASS ::
REQUIRE :: WXN-FBWC: fb=0x[0-9A-F]+ lvl=[0-9]+ e=0x[0-9A-F]{16} pat=[0-9]+ pcd=[0-9]+ pwt=[0-9]+ w=[0-9]+ fx=[0-9]+ -> LEAF BIT-IDENTICAL ::
FORBID :: WXN-FBWC: .*-> SKIPPED ::

# --- FATVERB (GR24) — the shell's file verbs bind the PROGRAM SOURCE, and a write verb asks first --
# --- These two legs run from the storage-ready service pass, NOT with the other shell fixtures at
# --- main.rs step 5: an earlier cut of them fired before `pci::init` and the USB publish and passed
# --- on `handles=global=absent sdhc=absent`, i.e. on all-false inputs, which is dead rather than
# --- quiet. Each leg DRIVES A REAL VERB (`ls_path`; `fs_rm` against an unresolvable name, so the
# --- gate is exercised and nothing is mutated) and asserts the binding that verb STAMPED, requiring
# --- the stamp counter to advance — so a verb that stops routing through the shared mount helpers
# --- fails the leg instead of inheriting an earlier answer. Falsified both ways on this host
# --- (2026-08-09): armed, both PASS; with `ls_path`/`fs_rm` bypassing the helpers,
# --- `readvol -> FAIL (… read_ran=false read=never …)` and `writegate -> FAIL (gate_ran=false …)`.
# --- SCOPE: `witness` only. They need no FAT image and no `sdhcblk` — the summary line's census
# --- reads `sdhc=unbuilt` on this spec's build and the legs still carry content, because the
# --- handle-agreement and counter halves are independent of which handles exist. The wait is
# --- BOUNDED (30 s, desktop_uefi's threshold): a boot that never gets a block device still emits all three
# --- lines with an empty census, so these REQUIREs cannot go red for want of a card.
# --- MINIMUM BUILD GENERATION — the FATVERB commit (2026-08-09); older images cannot print them.
REQUIRE :: TSTE: fatverb\.readvol -> PASS ::
REQUIRE :: TSTE: fatverb\.writegate -> PASS ::
REQUIRE :: \[fatverb\] storage witness: exec=[a-z-]+ read=[a-z-]+ gate=[a-z-]+ waited=[0-9]+ms handles=global=(present|absent) sdhc=(present|absent|unbuilt) ::
# SOCK-4 (added 2026-08-19): the transferable-sockets fixture flaked 6x visible only by eye —
# the spec never gated it (FIXTURE_FLAKES.md §1b). The gen-rebind fence fix (53c630eb) closed
# the slot_reused variant; this REQUIRE makes any recurrence a red gate, not a scrollback find.
REQUIRE :: SOCK-4: transferable sockets — grantee received \+ round-tripped the moved socket, grantor's migrated-away handle -EACCES, gen-rebind rejected, teardown clean -> PASS ::

# --- BT-BOND M1 / HOLOCRON (added 2026-08-21): the classed-record store's witnesses --------------
# --- HCR1 (2026-08-21): two knobs now, not one. `holocron` arms the STORE; `hcronst` (implies
# --- `holocron`) arms the two selftests that WRITE the boot medium at boot — the `store round-trip`
# --- pair below. So on a `UNAOS_HOLOCRON=1`-only capture the two fixture lines and the deferral
# --- bound appear and the two round-trips do not; every directive here is OPTIONAL/FORBID, so both
# --- arming levels and the knob-off default all stay green.
# --- SCOPE, and why these are OPTIONAL here rather than REQUIRE. This file's contract, stated at
# --- the top, is that BOTH the default (knob-off) and the knob-on builds pass it. `holocron` is
# --- DEFAULT OFF, so a REQUIRE would red the default `UNAOS_FATIMG=sf ./arroyo test 150` gate on
# --- every run — the exact failure the STOR-1 block above documents for its own knob-gated lines.
# --- So this file uses the idiom that block established: OPTIONAL presence (so a knob-on run's
# --- witnesses are recognised and a knob-off run stays silent and green) PLUS an explicit per-
# --- witness FORBID on the FAIL variant, which is what actually gates. The hard REQUIREs for the
# --- armed configuration live in `x86-holocron.spec`, whose whole scope is a
# --- `UNAOS_HOLOCRON=1 ./arroyo test-fat sf 150` capture.
# --- The BT-BOND design asks for a REQUIRE in THIS file; that is the one place the design and this
# --- tree could not both be satisfied, and the split above is the resolution — see usb_xhci.md §28.
# --- All four use the `-> PASS ::` idiom, so they DO add to the COUNT above on a knob-on run;
# --- harmless, because mbench COUNT is `>= n`, never `== n`.
# --- MINIMUM BUILD GENERATION — the BT-BOND M1 commit (2026-08-21). Older images cannot print them.
# --- VERIFICATION PROVENANCE: all six directives were replayed against a real capture from THIS
# --- host — `UNAOS_HOLOCRON=1 ./arroyo test-fat sf 150`, kept as
# --- `~/unaos-bench/scratch/qemu-x86-btbond-m1.log` because `unaos/target/serial.log` is overwritten
# --- by the next run — and against a knob-OFF capture of the same gate, where all four stay silent.
OPTIONAL :: \[hcron\] framing fixture: [0-9]+/[0-9]+ legs .*-> PASS ::
OPTIONAL :: \[btbond\] codec fixture: [0-9]+/[0-9]+ legs .*-> PASS ::
OPTIONAL :: \[hcron\] store round-trip: .*-> PASS ::
OPTIONAL :: \[btbond\] store round-trip: .*-> PASS ::
FORBID \[hcron\] framing fixture: .*-> FAIL ::
FORBID \[btbond\] codec fixture: .*-> FAIL ::
FORBID \[hcron\] store round-trip: .*-> FAIL ::
FORBID \[btbond\] store round-trip: .*-> FAIL ::
# --- THE FLUSH GUARD, restated for what it can actually assert (HCR1, 2026-08-21).
# --- This block used to read `FORBID \[hcron\] flush REFUSED`, and that line was unsound in both
# --- directions. The witness it forbade claimed "EHCI_HID is held … and this call site is inside
# --- it", but `EHCI_HID.is_locked()` is a GLOBAL predicate on a spin::Mutex: it reports that the
# --- lock is taken and never by whom. It therefore could not tell a flush issued from INSIDE
# --- `service_ehci_hid()` — the bug the seam exists to prevent — from an ordinary interleaving in
# --- which the `input` task held the lock while `usb-pump` sampled it. main.rs spawns both on the
# --- same svc_cpu and they are preemptible, so that interleaving is a scheduling outcome on a
# --- CORRECT build. A hard FORBID on it meant a benign schedule could red a spec three tracks share.
# --- Worse, the refusal returned before `flush_fails`/`gave_up`, so it never consumed the flush
# --- budget: while the store was dirty and the lock contended it printed once per main-loop pass,
# --- without bound. The guard now DEFERS instead of accusing, and caps its own witness at
# --- HCRON_DEFER_NOTES lines per boot.
# --- WHAT IS ACTUALLY FORBIDDEN, and is asserted instead:
# ---   * the deferral BOUND failing. The fixture takes EHCI_HID for real, drives `flush_if_dirty`
# ---     past the escalation point (4096 + 64 passes), and proves every pass deferred, ZERO writes
# ---     were issued, and the witness went quiet at the cap. Its FAIL variant is exactly what a
# ---     regression to the unbounded print looks like, and it is reachable on every armed run rather
# ---     than only on the schedule that happens to contend the lock.
# ---   * the store giving up on its writes over a volume this gate believes is writable.
# --- What is NOT forbidden: the deferral witness itself. It is the guard working, on a reading that
# --- cannot name a culprit, and a line that can fire on a correct build must never gate a shared spec.
OPTIONAL :: \[hcron\] deferral bound: .*-> PASS ::
FORBID \[hcron\] deferral bound: .*-> FAIL ::
FORBID \[hcron\] flush -> .* GIVING UP

# --- SYNC-FOLD (trunk fold, 2026-08-22) — MUST-CARRY 2. NEITHER SIDE OF THE MERGE TOUCHES THESE
# --- TWO FACTS, so the fold produces no signal about them and the battery was measurably blind:
# --- fold-v2's pure merge replayed `MBENCH PASS — 31/31 required witnesses, 0 forbidden hit(s)`
# --- over a boot whose serial carried `WINX-8 ... FAIL — windowed=true presents=0` and two
# --- ring-3 kills. `442f1cfa` (pi's WINX-8 fix) is now IN trunk, so the fault it convicted is
# --- gone — but the SPEC that could not see it is still the spec, and that is what these lines fix.
# ---
# --- `threads` is pinned at 2 on purpose: worker A dying while B lives prints 1, which is exactly
# --- the half-failure the old spec could not distinguish from health. `presents` is left `[0-9]+`
# --- because the emitter already refuses PASS below `WINX8_MIN_PRESENTS`, so a second floor here
# --- would only be able to disagree with it.
REQUIRE :: WINX-8: VUG\.ELF end-to-end — loaded \(entry 0x[0-9a-fA-F]+\) \+ windowed \+ [0-9]+ presents with 2 ring-3 thread\(s\), killed \+ row reaped by the kill \(free [0-9]+->[0-9]+/[0-9]+, exited [0-9]+->[0-9]+\), teardown clean -> PASS ::
# --- And the narrow FORBID on ring-3 kills. U1b's three DELIBERATE fault-isolation tasks
# --- (`u1b-wild-write`, `u1b-code-write`, `u1b-stack-exec`) are the only legitimate emitters in a
# --- green run — measured 3/3, no others, on both x86 legs — so they are excluded by name prefix
# --- and everything else convicts. RX-FINALPAGE's refused clone faults at LOAD time
# --- (`:: elf: REFUSED rx-crosses-final-window-page ... ::`), never in ring 3, so it contributes
# --- nothing here. Kept narrow deliberately: a blanket FORBID would red the fixture every boot.
# --- Lookahead-free by the SPECFIX portability rule (2026-08-18): foreman's Rust regex refuses
# --- look-around and its preflight is all-or-nothing — one lookahead here would silently disarm
# --- the whole spec if this file is ever fed to it. Prefix-factored alternation, unit-tested
# --- 8/8 against the original `(?!u1b-)` semantics (rmbp 8, 2026-08-27).
# --- MEMROOM's `leg=fault` (LEDGER SR10716's lane faults) is a fourth deliberate one: its program runs as `bg-user`, like any
# --- background program, and writes address 0 from its own instruction at 0x10000000011. That one line is let through; the
# --- same name with any other address, and every other name, convicts. Same factoring, tested on 26 lines.
FORBID :: RING-3 FAULT: task '(?:u1b[^-'][^']*|u1[^b'][^']*|u[^1'][^']*|[^ub'][^']*|b|b[^g'][^']*|bg|bg[^-'][^']*|bg-|bg-[^u'][^']*|bg-u|bg-u[^s'][^']*|bg-us|bg-us[^e'][^']*|bg-use|bg-use[^r'][^']*|bg-user[^']+|u1b|u1|u|)' KILLED
FORBID :: RING-3 FAULT: task 'bg-user' KILLED — (?:non-canonical|vec=.*(?:rip=0x(?:[^1]|1[^0]|10[^0]|100[^0]|1000[^0]|10000[^0]|100000[^0]|1000000[^0]|10000000[^0]|100000000[^1]|1000000001[^1]|10000000011[^ ])|cr2=0x[1-9a-f]))

# ── CONTRACT (SPECRUN, 2026-09-15) ──────────────────────────────────────────────────────────────
# A PINNED LINE IN THIS FILE IS CHANGED TOGETHER WITH THE KERNEL LINE IT PINS, IN THE SAME COMMIT —
# re-pinned to the new wording (naming the arc that changed it), or dropped with the reason stated.
# It is never worked around by teaching the kernel a SECOND spelling of the same witness. That is
# what an unrun spec cost this tree once: STORWAIT added a second `storage settle:` line rather than
# edit the `[fatverb] storage witness` REQUIRE this file pins verbatim — a pin no command was
# reading, and still expensive.
#
# WHY THIS BLOCK IS AT THE TAIL AND NOT THE HEAD. Ledger rows, queue rows and kernel comments across
# this tree cite pinned lines POSITIONALLY (`x86-fat.spec:238`, `pi4-regression.spec:1549`,
# `jetson-sync1.spec:1839`, `crates/kernel/src/shell.rs:4933` -> `x86-fat.spec:156`). A header insert
# moves every one of them by the same amount, silently — rmbp-ledger PI5 names tail-append as this
# repo's safe form for exactly that reason. The contract is ENFORCED, not merely written: see below.
#
# WHO RUNS THIS FILE, and the gate that makes the answer mandatory:
# RUN-BY: verb:test-fat — `arroyo` names this file in code as `X86_FAT_SPEC`; `x86_spec_replay`
#          replays it on every `./arroyo test-fat sf` and `UNAOS_FATIMG=sf ./arroyo test`, AFTER the
#          fault scan and the TESTTRUNC completion verdict, and its rc is the verb's rc.
#
# GATE-SPECROOTS (`scripts/spec-roots.sh`, a leg of `./arroyo check`) reds by name on any spec under
# scripts/specs/ that is neither named in `arroyo`'s CODE nor carries a RUN-BY line above — and a
# `RUN-BY: verb:` claim is cross-checked against `arroyo`, so this file cannot claim a runner it
# does not have. "A replay spec no gate command runs is a silent landmine."

# ── SPECROWS (rmbp seat, 2026-09-16): THE FOUR WITNESSES THIS LEG LANDED WITH NOBODY SCORING ────
# TAIL-APPENDED, never inserted: `x86-fat.spec:156` and `:2` are cited POSITIONALLY from
# `crates/kernel/src/shell.rs`, `docs/env-knobs.md` and `docs/dev/QUEUE.md`, so a header insert would
# silently move both (rmbp-ledger PI5). Every line below is new; not one existing line moved.
#
# WHAT THESE FOUR ARE, and why their absence was a hole rather than an oversight. SPECRUN wired this
# file to `test-fat`, and the 32 pins it wired were MEASURED — i.e. they were the pins that existed
# THEN. Four witnesses landed on this leg AFTER them, each with a go-red of its own and none with a
# pinned line, so a regression in any of them rode a green `./arroyo test-fat sf`:
#
#   STORWAIT (`60e62d95`)  `:: [fatverb] storage settle:` — the wait that settles on the BOOT
#                          MEDIUM's enumeration rather than on the SD reader's mere presence. That
#                          commit's own comment at `shell.rs:4784` says it added a SECOND line
#                          rather than fold the field into the line `:156` pins, because "editing
#                          that spec is outside this change's brief" and the spec was unrun. The
#                          spec is run now, and the debt that comment names is paid HERE: the second
#                          line is pinned, so the two spellings are one pinned pair, not a stray.
#   STORSLOT (`265542b9`)  `:: STORSLOT: claim …` + `:: USBREG: publish …` — the per-device storage
#                          record. Before it, ONE field held the configuring slot, so a second
#                          mass-storage device overwrote the first and the FIRST was never brought
#                          up: no SCSI chain, no geometry, no registry row, NO WITNESS. A defect
#                          whose symptom is silence is exactly the defect a FORBID cannot catch and
#                          a REQUIRE can.
#   X86BIND  (`fix-serial`) `:: X86BIND: root=global:/KERNEL.ELF … -> PASS ::` — the root walk's own
#                          verdict, naming WHICH volume became `/` and by what evidence.
#
# THE SHAPE, NOT THE NUMBERS (SPECROWS' rule, and each of these has a reason). `waited=[0-9]+ms`
# moves with host load — 0 ms, 131 ms and 198 ms are all recorded green on this bench. `slot=`/`ix=`
# are enumeration order. `disks=` is 1 on the plain leg and 2 under `UNAOS_USB2`, which is why this
# file can stay the spec for BOTH: the pin says AT LEAST ONE disk was published, and the two-stick
# fact is the knob-leg's, not this one's. `serial=0x…` is a volume ID that changes every build, and
# `agrees=` is `no` on this leg by construction (the ESP the firmware booted is not the volume the
# walk binds) and `yes` on the AHCI leg — so it is matched, not fixed, and x86-ahci.spec pins the
# `yes` where `yes` is the fact.
#
# WHAT *IS* FIXED is the load-bearing half of each line: `settled=found` (the medium answered, as
# opposed to a deadline expiring), `root=global:/KERNEL.ELF` (this leg's root IS the USB volume) and
# `layout=true`. MEASURED against this bench's recorded `test-fat sf` captures —
# `storwait-logs/final-testfat-serial.log` and `defaultmedium-logs/serial-testfat-sf.log` for the
# settle and X86BIND lines, `storslot-logs/control.serial.log` (one stick) and `…/twostick.serial.log`
# (two) for STORSLOT/USBREG — plus the live gate run recorded in this commit's body.
REQUIRE :: \[fatverb\] storage settle: waited=[0-9]+ms settled=found handles=global=(present|absent) sdhc=(present|absent|unbuilt) ::
REQUIRE :: STORSLOT: claim slot=[0-9]+ ix=[0-9]+ devices=[0-9]+ — mass-storage record taken; SCSI bring-up deferred to the main loop ::
REQUIRE :: USBREG: publish slot=[0-9]+ lun=[0-9]+ ix=[0-9]+ block_size=[0-9]+ num_blocks=[0-9]+ disks=[1-9][0-9]* ::
REQUIRE :: X86BIND: root=global:/KERNEL\.ELF serial=0x[0-9a-f]+ by=[a-z]+ bootinfo=0x[0-9a-f]+ agrees=(yes|no) mounts=[0-9]+ layout=true -> PASS ::
# THE FORBID PARTNERS — three REAL red spellings, each one a string the kernel actually emits, not an
# invented negation. `settled=ceiling` is the deadline expiring on a machine that never showed the
# kernel its disk (`shell.rs:4767`); `storage records FULL` is STORSLOT's own array-exhausted arm
# (`xhci/mod.rs:4128` and `:15321`), a device configured and then forgotten; `root=-` is the root
# walk's no-volume answer (`root=- reason=kernel-not-found-on-any-volume -> FAIL`). The builtin
# `-> FAIL` forbid already convicts the third, but only the third, and only by its verdict token —
# these name the SUBSYSTEM in the replay table, which is the sentence a reader needs.
FORBID :: \[fatverb\] storage settle: .* settled=ceiling
FORBID :: STORSLOT: storage records FULL
FORBID :: X86BIND: root=- 

# --- VFSWIT: THE PER-MOUNT `[vfs]` WITNESSES — one line per BOUND PREFIX ------------------------
# WHY THIS BLOCK EXISTS, and it is the same defect the STORSLOT note above names: a defect whose
# symptom is SILENCE. CARDROOT (2026-09-17, `docs/dev/OS/09_FILESYSTEM/layout.md` §1.6.7) measured
# `[vfs] root mount` and `[vfs] volume mounted` at **0 lines** on two x86 captures whose `/`, `/boot`,
# `/apps` and `/volumes/UNAOS SDHC4` had all bound correctly — dead since X86BIND, because `bind`'s
# one-shot announce latch was spent by the FIRST mount table, which on x86 is built at serial ~line
# 156, before any disk has enumerated. The wire that carried the fact instead was `:: volid: mount …`,
# which rides a fixture. VFSWIT moves the latch to the first table that BOUND A ROOT, and these four
# lines are what makes that falsifiable: put the latch back on the first table and every one of them
# reads 0 and this spec FAILs (measured — see the commit body's go-red).
# THE SHAPE, NOT THE NUMBERS, per this file's own rule three screens up. `source=` is the enumerated
# backend (`global` on this leg, `sdhc` for the home-soil volume), `rw=` is a RUNTIME posture sampled
# off the backend being mounted (§1.5 of the layout document: a `Default`-sourced mount's veto is
# FRGUARD's `default_writable()`, so no value is fixed anywhere), and the home-soil volume's NAME is
# the card's own label. What is FIXED is the sentence: this prefix bound, and it said so ONCE.
REQUIRE \[vfs\] root mount / = fat boot volume source=[a-z-]+ rw=(yes|no) ::
REQUIRE \[vfs\] boot mount /boot = fat boot volume source=[a-z-]+ rw=(yes|no) ::
REQUIRE \[vfs\] apps mount /apps = fat boot volume source=[a-z-]+ rooted=[A-Z0-9]+ ::
REQUIRE \[vfs\] volume mounted /volumes/.+ source=[a-z-]+ rw=(yes|no) ::
# `/volumes/data` is CARDROOT's fifth mount and it is OPTIONAL here on purpose, not by oversight:
# `make-fat-img.sh` builds the sf image WITHOUT a `DATA/` directory, so this leg's boot volume has no
# data set to mount (layout §1.6.7's table: `mounts=4` on the image as built, `mounts=5` on the same
# image with `DATA/` added by hand). A REQUIRE here would pin a fact about a DIFFERENT image.
OPTIONAL \[vfs\] data mount /volumes/data = fat boot volume source=

# --- FATREPLACE (LEDGER SR10253, BP-storage-29): `tests replace` — a whole-file replace of /FRPL.TXT by the FAT chain
# --- swap with a fault at EACH device write index (err / err-after / cut / busy), readers and a held descriptor at
# --- every index, a stale and a concurrent descriptor-style grow, then the trash index writer. Registered on
# --- `fat::probe_once` (the pass with a live FAT volume), run there under tests-at-boot. REQUIRE the PASS with its
# --- zero counters; FORBID its FAIL and its SKIP (a skip on this lane would be an unexercised replace).
REQUIRE :: FATREPLACE: writes=[0-9]+ publish_at=[0-9]+ cases=[0-9]+ replaced=[0-9]+ kept=[0-9]+ unsure=[0-9]+ mixed=0 reader_mixed=0 desc_mixed=0 desc_reverts=0 stale_refused=1 clobbered=0 .* create_mixed=0 .* contended=blocked nametie=true fence=true .* xclaim=ok .* xclaim_dup=0 spacer=true stagechoice=true dirrace=ok lostpub=ok stalewriters=ok,ok,ok claimfault=ok alias=same movewin=one,withdrawn,dup,withdrawn,withdrawn,dst resolve=one,nofree rorder=ok rskip=ok rcross=left fields=same rowmismatch=left rdir=one barrier=issue-order-only .* -> PASS ::
FORBID FATREPLACE:.*-> FAIL
FORBID FATREPLACE:.*-> SKIP
# JOINHOOK (SR10296): two legs left `tests replace` / `tests blkbusy` for their owners' files: the Trash index writer over the
# chain swap (`tests trashwrite`, fs/trash.rs) and prefs' strict read against a busy device (`tests prefsbusy`, prefs.rs).
REQUIRE :: TRASHWRITE: first=Ok\("replace"\) second=Ok\("replace"\) back=true -> PASS ::
FORBID :: TRASHWRITE: .* -> (FAIL|SKIP)
# PATHREADCOST (SR10302): 64 reads by path build the mount table only when a volume changed (`tests mountcache`).
REQUIRE :: MOUNTCACHE: reads=64/64 held=true builds=[0-9]+ changes=[0-9]+ forced=[1-8]/8 same=true mid=ok fact=ok clone=ok list=ok usb=ok swap=ok remount=(ok|skip) stage=(ok|skip) root=[a-z]+ -> PASS ::
FORBID :: MOUNTCACHE: .* -> (FAIL|SKIP)
REQUIRE :: PREFSBUSY: strict=err loan=true -> PASS ::
FORBID :: PREFSBUSY: .* -> (FAIL|SKIP)
# READSIDE8 (LEDGER SR10256): a FatError::Busy keeps its one word through fat_err and is -EAGAIN;
# READSIDE9 (the ONE-WAIT rule): the x86 VFS asks ONCE and adds no wait of its own (the wait is the block layer's park: the BLKBUSY lines).
REQUIRE :: BUSYWORD: word=.* fat=1 native=1 eagain=1 wait=block asks=1 ms=[0-9]+ vollock=once clear=1 -> PASS ::
# BLKBUSY (LEDGER SR10274): that one wait itself, a ring-3 path syscall's body parked behind a held device (fs/fat/replace.rs tail).
# READSIDE10: each leg by name (a skipped or failed leg cannot sit under a PASS), and no SKIP on this lane (6 CPUs, a FAT volume).
REQUIRE :: BLKBUSY-FX: A=ok\(.*\) R=ok\(.*\) W=ok\(.*\) K=ok\(.*\) P=ok\(.*\) X1=ok\(.*\) X2=ok\(.*\) -> PASS ::
FORBID :: BLKBUSY(-FX)?: .*-> FAIL
FORBID :: BLKBUSY-FX: .*-> SKIP
# R14 (D1): the x86 directory lock is real and the tripwire counts inside it at depth 0, so a roster overlap
# report on this lane is a second directory or FAT writer outside the lock.
FORBID :: FATRACE:

# --- REMFAT (LEDGER SR10272, REMFAT-R2): `tests remtrash` — a removable card has no Trash. It needs a removable FAT
# --- card, i.e. `UNAOS_USB2=sf`. On a `tests-at-boot` build it runs at the first removable mount, so this lane (one
# --- stick, no card) prints no REMTRASH line; the PASS is REQUIREd in x86-usb2.spec (the two-stick leg) and only the
# --- FAIL is FORBIDden here.
FORBID :: REMTRASH: .* -> FAIL
