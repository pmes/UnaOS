REVIEW: PASS WITH CONDITIONS

WCVERIFY final, commits b9275d48e, 65d69df16, c4892db1f, 2cf53e3ca at tip 7c7a5330a. Read by sha; nothing built or run. Paths under
unaos/crates/kernel/src. The merge of exec-kernel8cert was not reviewed. Fit to land with C1 in.

# Condition before landing

C1. A kernel fault on aarch64 can now miss the panel. `aarch64_fault_handler` (arch/aarch64/exceptions.rs, prints from line 695) writes
    `=== AARCH64 EXCEPTION ... ===` with `serial_println!` and then halts. It does not panic, does not call `enter_panic_mode` and does not call `panic_screen`.
    `window_on_panel` (video/fbcon.rs) lets a line through only for a routed console, PANIC_MIRROR or `in_panic_mode`, so with a window open before the handoff
    these lines go to serial only and the machine stops with nothing on the glass. Before 2cf53e3ca they were drawn. After the handoff nothing
    changes: they were not drawn then either.
    Fix: call `crate::serial_ring::enter_panic_mode()` just before that first print, after the heal paths have returned. One line. It also takes the serial
    path off its lock, as the x86 fault handlers do.

# Queue

Q1. `PANEL_PAINTERS` is never repaired. A task killed between its add (fbcon.rs:1464) and its sub leaves it above zero, and then every create that opens a first
    window waits out the whole bound, for the boot, after the handoff too. Return at once from `panel_yield` when the GUI holds the panel (`gui_held`).
    Only the split path has this (x86, and aarch64 under `orindefer`).
Q2. `milestone` (fbcon.rs, x86) also stands down for a window, but its skipped lines are not added to the count, so the "went to serial only" line under-reports.

# L1, L2 and the check

- L1: right. The bound is tested only for a row that is not compat, has an owner, and is outside the kernel-owner band. Login, lock, dialogs and the notice are never
  refused by it. A refused app goes through `note_open_refused`: a serial line and the notice. The notice is compiled with `login` only, as it was for the
  window limit, and its text says too many windows are open, which is close enough. `live_window_count` takes TABLE before the create does, not inside.
- L2: right. A block with no room for the link returns false and is freed. `blocks` now counts only linked blocks, so BUSY returns to zero.
- c4892db1f: right. It asks again at a later pass end, and the subtraction saturates.

# The console fix, 2cf53e3ca

Ordering: right. The count goes up under TABLE before the row is in; the painter reads it under FBCON, and a split painter registers under the same lock. So once
`panel_yield` has had the lock and seen no painter, no console line is on its way to the panel.

Count balance: right by reading. One place adds (create), two take away (`close`, `close_owner`), each beside the row write, and `compat` is not changed on a live row.

What a person might miss, before the handoff only (`_print` returns at its first test after `detach`):
- panic: drawn. `in_panic_mode` is set before the text and `panic_screen` drops the route. x86 kernel faults call `panic_screen`: drawn.
- aarch64 kernel fault: C1.
- disk unlock and recovery words: a login window, not console text. Unaffected.
- the shell before a desktop: it draws through its own screen after the handoff. Unaffected.
- an ordinary boot message printed while a window is open: serial only, and the count is shown at the next line drawn. If the boot stops right there, the last
  lines are not on the glass. Acceptable for a fixture window; it is the reason C1 matters.

The wait in create: after TABLE is released, and no lock is held by `create_inner` there. The console window's own create does not hold FBCON. It is bounded at a
million tries. A masked caller can meet a painter preempted on its own core and then spends the whole bound, once, before the handoff. Not measured; gaveup=0 in
the runs. After the handoff it returns on the first try (but see Q1).

A window left open by a dead program: the teardown calls `close_owner`, which lowers the count. A window left by the boot itself silences the console only until the
handoff, and from there fbcon is off the panel by design and the shell has it. So no lasting loss on the bare Pi image.

# Correction to my last review

I wrote that on the bare Pi image a person's program could be drawn over by console text. The builder traced it and that is wrong: such a program starts after the
handoff, when fbcon no longer draws. What was drawn over were the boot's own test windows.

# Runs, from the logs

serial-pi.log (no card): panel-yield lines=187 gaveup=0, wc-d 17 PASS 0 FAIL. serial-pi-r4.log: lines=0, 18 PASS 0 FAIL. serial-x86-r4paygo.log: 40 PASS 0 FAIL 3 RACED, so
the paygo condition of the last round is met.
