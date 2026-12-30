REVIEW: PASS WITH CONDITIONS

BIGWIN B1-B7 as built, `ecb125b34..9d78e0533` (branch exec-platform). Read by sha; nothing built, nothing run, no file of the
repository touched. Paths are under unaos/crates/kernel/src; wm = video/wm.rs, x86 = arch/x86_64/syscall.rs,
arm = arch/aarch64/syscall.rs. "By reading" means exactly that; what a log shows is named as a log.

No use-after-free or repeatable leak was found on a path a program can drive. Two ordering holes remain that need a second,
rare event (a dead core that revives; a core stalled for longer than a whole teardown). Both have small fixes.

# 1. Conditions to land

Before landing (code):

C1. Forgiveness count, wm:10903 and wm:10918. FORGIVE_SEQ moves once, at the head of `blit_debt_forgive`. This is what
    condition 3 asked for, and it is not enough. Sequence: the count moves; the core declared dead revives, drops its old
    guard, and enters a new pass that snapshots a run published AFTER the count moved; the loop then claims that new entry and
    takes it off BLIT_ACTIVE. The run's pub_seq equals the count, so `blit_quiet_since` (wm:34257-34274) skips the forgiven
    credit and answers quiet while that core reads. Fix: also bump the count inside the loop, after the BLIT_NET claim and
    before each `BLIT_ACTIVE.fetch_sub` (wm:10918). A run the pass could have seen was published before its enter, so before
    that bump. One line.

C2. `present_swap` reads the live-drag state before TABLE (wm:34538) and uses it under TABLE. If the release lands between,
    `frame_release` (wm:35195) clears the frame first and the swap then sets it again from RS_G: the window keeps a frame, or a
    crop of its surface, with no drag alive, and `on_panel` is skipped. Cosmetic, no memory risk. Fix: read RS_ZONE / DRAG_WIN
    after `table()`. `resize_finish` clears the zone before it takes TABLE, so that is sufficient.

C3. The pacer charge can land on the wrong tenant, wm:34980-34983 and wm:35077-35081. The charge is swapped out of PACE_HELD
    and released in two steps. A core stalled between them, while another core finishes the owner's teardown, makes
    `slot_end` (usermem.rs:198) print a false `[mem] leak`. The late `release_what` (usermem.rs:420) carries no generation, so it
    then takes up to one pair (2 x surface) off the NEXT tenant's books. Masked, a few hundred ns wide, but it is the M
    review's class. Fix: carry the slot's SGEN with PACE_BY and drop a release whose generation is past.

C4. aarch64 teardown order, arm:4538 against arm:4551. `win_close_asid` ends in `surface::sweep` (arm:12776), and the belt
    `wm::close_owner` runs after it. That belt's own comment says it exists for a wm row whose entry was already taken out; if
    that case ever happened, the sweep would free a run the row still names. x86 `win_close_slot` (x86:4768-4784) has no belt at
    all. Not reachable today: syscall bodies are IRQ-masked on both arches, close does not yield, and teardown runs at the
    last release only. Fix: clear the owner's wm rows immediately before `sweep` on both arches, so the sweep's precondition is
    made true rather than argued.

Before landing (evidence):

C5. Isolated red runs: see section 6. Required: `inflight` alone; `sweep` alone (leaked_kb).
C6. The Pi image was built before the last wm.rs change. `on_panel` runs on aarch64 too (wm:34496, 34554, 24159). Rebuild at the
    landing tip and show WC-B 0xfffff again. If C1-C4 are applied, the x86 lane needs re-running as well.
C7. Nothing reads `on_panel`. Add one check to `tests bigwin`: after CREATE2 at the edge size, the outer box is inside the work
    area. It is a few lines, and that is the exact defect the first run found.

Queue rows, not blocking:

Q1. `[wc-d] verify` does not know the window edge (section 5). While it fails on nearly every window, it cannot show a real fault.
Q2. The whole-surface mirror copy. `pace_shadow_source` (wm:2226) copies `surf_len` for every paced pass of the window, even for a
    one-row band, with both copy locks held, inside COMP_GATE. At 288x288 that was 0.3 MB; at 2880x1800 it is 20 MB. Measure on
    metal before the first shipped program uses CREATE2.
Q3. `told` (wm:35174) is reset only by a swap (wm:34549). A program that refused or missed a size is never told that same size
    again, so repeated Ctrl+Shift+arrow presses go dead. Reset it in `frame_release` and on the key path.
Q4. Every CREATE2 prints a serial line. With SYS_WIN_CLOSE now on x86, a create/close loop is an unbounded flood. Cap it.
Q5. `inflight=fail(no-quiet)` is the wrong word when the pinned run was freed at once (section 6). Rename that arm.
Q6. The comment above allocator.rs:169-171 still says a build without the desktop "links none of it"; false since 8d18c7518.
Q7. A syscall buffer inside a CREATE2 surface answers -EFAULT on both arches (x86:2977, arm:7191). Safe, and it closes the
    copy-versus-unmap race, but una-abi does not say it: a program cannot read a file straight into its surface.

# 2. The fourteen conditions

1  Close/present order: HELD. Entry and row are exchanged under one WINDOWS hold (x86:3800, 4719; arm:12559, 12650), and
   `present_swap` installs only if owner and old run still match (wm:34534-34545). Close: entry out, wm row clear, then the run
   (x86 `sys_win_close`; arm:12736-12744). Exit: sweep last (x86:4784, arm:12776). See C4.
2  Counted reads: HELD. Pinned under TABLE at wm:1680, unpinned at wm:1769 after the pacer copy (1741) and `wcg::on_present`.
   There is no early return between them, and the span is IRQ-masked, so a kill cannot strand the count. aarch64 neither sums nor
   names a frames surface between its two holds (`win_surface_summed`, `win_surface_held`).
3  Forgiveness count: BUILT AS WRITTEN; the condition itself was short. C1.
4  Bounded legs: HELD (`bigwin_until`, 200 ms; the pinned leg wants quiet seen within 1 s).
5  Legs on a kernel row: HELD (`surface::swap`, `test_bind`, runs with SLOT_NONE).
6  aarch64 branches on row kind: HELD (arm:12736, 12767, and both present paths).
7  FB_WIN_ROWS = 126 on both backends, asserted: HELD. Row 125 ends exactly at the page end.
8  PACE_EPOCH: HELD. Bumped under TABLE; the refresh sets OK, then reads the epoch (wm:2151); the band path refuses a stale one.
9  Pacer copies: HELD. One ask for both, both or neither, the pass never grows a frames mirror (wm:2226).
10 Locked copies: HELD. `alloc_slot` skips the wm slot; the live path (held, then released) is in serial-x86-b7a.log.
11 Leak check: HELD, read from `slot_end`'s own record per slot.
12 `run_allocs` and one retry: HELD.
13 Shared code at the tail: HELD. The arch terms are the forgiveness test and the acked/missing term only.
14 NOT DONE. A stale clause in a scratch design file, no code effect. Accepted.

# 3. The departures asked about

- Pacer copies freed directly under both locks: SOUND. Every reader holds a copy's lock for its whole read. The pass keeps the
  guard as `_shadow_pin` (wm:6239) for the whole window iteration, past the draw, WC-G and `verify_window`; the presenter writes the
  shadow under its lock. Quiet and in-flight steps would add nothing.
- Charge moved to the kernel after a lock give-up: NOT a repeatable drain. One wm slot holds at most one pair and stays out of
  use until the pair is out; the bytes count in the global term meanwhile, so they lower what may be asked; every pass end, mint
  and free retries. Only a dead lock holder keeps a pair, for the boot. That is already a queue row.
- One run list with states: SOUND. LIVE to LEAVING is a compare-exchange, RETIRED is stored last, and unlinking happens under
  RUNS. Two callers cannot free one run.
- aarch64 stores checksum 0 for a CREATE2 present: ACCEPTABLE. WC-B re-presents its first window last for this reason.
- `on_panel` (wm:35119): it cannot resize a window; it writes x and y only. It uses the same bounds as `move_to` (wm:2412-2417), so
  a window a person placed already satisfies it at its current size and does not move. It moves a window only when the
  program's own surface grew past the panel edge, and then left/up by the overflow. During a live move drag such a swap can shift
  the window once; the next motion puts it back under the pointer. No fixture reads it: C7.
- Remaining departures: I found no written list of twelve in the commit messages, the ledger row or the evidence, so I judged the
  five named in the request plus what the code shows. If a list exists, the rest of it is unreviewed as a list.

# 4. Memory, use-after-free, hostile programs

Memory. Every path was followed for a kill at each step:
- between ask and mint: the grant is pending; `slot_end` returns it and bumps SGEN, so a stale commit or cancel touches nothing.
- mid-zero, including mid-RESURFACE: the run is on RUNS before the first yield; `sweep` frees it uncharged, the grant returns as above.
- between map and commit: both are in one masked WINDOWS section, and `charged` is set with the commit.
- after the swap, before the old run is freed: still LIVE under its slot, so `sweep` finds it.
- refused after mint: `abandon`/`refuse` free the run, then settle the grant. The run was never mapped or shown, so it frees at once.
The M review's two mistakes: a grant bound before a slot reset is NOT present. A charge on the wrong slot is present only as C3.
A retired run is counted on the kernel's books before it leaves the owner's.

Use-after-free, by reader:
- composite pass: IMPOSSIBLE, not merely unlikely, except for C1. The row snapshot and `BlitGuard::enter` are one TABLE section
  (wm:5957) and the pass never retakes TABLE for a surface. The freer clears or swaps the row under TABLE first, so any pass that
  saw the run is already counted. The guard lives to the end of the pass, so WC-G, `verify_window` and the side-by-side checksum are
  inside it.
- pacer: the copy is under its own lock, the source under the in-flight count.
- thumbnails (`thumb`, wm:30363), scroll bar (`ring3_bar`), `surface_pixel`: read or write under TABLE.
- screenshot, drag proxies: no reader outside wm.rs dereferences a window row's surface (searched by `.surf`; the hits are the
  kernel windows' own buffers).
- info page: it holds sizes and an offset, never a kernel pointer.
- another core's stale translation: x86 frees only when every core acked the shootdown, else retires; aarch64 waits in `dsb ish`.
- two cores in a shootdown while masked: each catches up its own flush while it waits, and a late core gets the NMI. No deadlock.
There is still no leg that races a pass with a close; that queue row is honest. The argument above is the order rule, not luck.

Hostile program:
- overflowing sizes: clamped as u64 to the edge (at most 0xFFFF) before any arithmetic (wm:34378). 0 and unknown flags: -EINVAL.
- RESURFACE storm: at most three surfaces charged at once (shown, pending, new). A superseded one was never shown and frees at once.
- CREATE2 until refusal: ends at the info rows (-EMFILE), the VA hole (reason=window) or the budget. All free what they took.
- never answering a resize: the frame snaps back at release.
- stale handle or stale address: -EBADF or -EACCES by the entry; a store through the old address after the swap faults that program.

# 5. The pixel fault: the verifier, not the drawing. It predates this work.

The bad pixels are the window's own 1-pixel edge. `desktop::edge_paint` (video/desktop.rs:1026, called at wm:20906) paints it AFTER the
content: the box's outermost column on each side and its last row. `verify_window` compares those pixels with the program's
surface and has no excuse for them. The arithmetic is exact: a w x h window has w + 2(h-1) such pixels, and
1200 + 2 x 602 = 2404. The first is the content's top-left pixel because the left edge starts there. `got=0xbcbec2` is the edge ink
in every one of the 39 lines.

In serial-x86-b7b.log, of 36 whole-window failures 33 match that formula exactly. Two (640x460) are 4 short. One (720x480)
is 448 over and carries `moved=488`: its program was repainting. The 3 banded ones match two side columns on the band's rows
once the `occluded=` pixels are added. So stride, first rows, title overlap and `on_panel` are all ruled out for BIG's window: its other
721196 pixels matched, which is good evidence for the new surface path.

Predates: `edge_paint` came with aa8788c8b (2026-10-13), an ancestor of the base. Older captures show the same ink and
formula: exitstack/serial-f4.log 41 FAILs (30 of 38 whole-window exact), exitstack/serial-s2.log 44 (34 of 41),
stor1mv/runs/serial-i1.log 29 (21 of 26), striaunitedk/serial-H.log 38 (27 of 35). Of the 39 in this run, 38 are other windows and
one is BIG's; BIG's is new only because the window is new. The Pi logs of this work show 0 FAIL.

# 6. The red run

One run with eight mutations. By reading which mutation can reach which field:
- attributable as run: kzero (no zeroing), quiet (quiet always true), pacer (exempt), refuse (cap ignored), guard (guard mapped),
  reuse (only "the replaced run not freed at the present" gives reuse=0 here).
- `inflight` is NOT shown: it printed `fail(no-quiet)`, the arm for "no quiet moment was seen". By reading, that is what the
  mutation causes (the pinned run is freed in the swap, so the loop never runs), but the line cannot be told from a run that never
  got a quiet moment. ISOLATE, with Q5's word fixed.
- `leaked_kb` is NOT shown for one reason: two mutations feed it (no free at present, no sweep). ISOLATE the sweep alone. Expect
  it from the `guard` launch only, since `big win` closes its windows before it exits.
- never red: `past=` on WINRESIZE, the forgiveness arm, a pass racing a close. `past=` is worth one mutation in the same batch; the
  other two stay queue rows.

# 7. Rest

- 8d18c7518: RIGHT FIX. The high-water functions now carry the cfg of the test module that calls them; both plain builds went from
  rc 101 to rc 0 per its message. Cost: one load and compare per allocation under a lock already held. See Q6.
- una-abi: 50 lines added, 0 removed, all in the tail block. Numbers 77 and 78 follow 76, asserted.
- Other files: the 28 in the diff are the kernel, BIG.ELF, two specs, TESTS.LIST and docs. I found no list of guarded files in LAWS.md or
  PLAYBOOK.md by that word, so "no other guarded file" is confirmed only for una-abi.
- The x86 lane is rc=1 on other fixtures' FAIL lines. Apart from `[wc-d] verify` I did not check whether those predate this work.
