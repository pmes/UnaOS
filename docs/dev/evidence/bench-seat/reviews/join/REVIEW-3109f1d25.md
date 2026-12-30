# REVIEW 3109f1d25: exec-join, delta 250553403..3109f1d25

Commits: fe4c061ce (F78, F79), ba018d399 (reconcile's lock order), 31765732e (one name per stick).
Read by sha only. Nothing was built, booted or run. Paths are under `unaos/crates/kernel/src`.

## Verdict

**This tip may go to the remote.** F78 and F79 are closed by reading. I found no blocker.
The four new findings (F80 to F83) are low and narrow; F82 and F83 are older than this delta.
The ledger says it too: these three fixes are type-checked only, no boot has run them.

| Finding | State | Why |
|---|---|---|
| F78 (SR10533) | closed by reading | `left_settle` (`arch/x86_64/linuxabi/proc.rs:196-215`) removes an entry from LEFT only after its files were cleared. A taken lock leaves it listed for the next pass. An entry that is only waiting for that no longer counts as "in a call" (`left_in_call`). |
| F79 (SR10534) | closed by reading | `not_clean` (`fs/removable.rs:1062-1074`) takes RESOLVING, lets it go, then takes MOUNTED. A volume moving from the first to the second is seen in one of them. |

## 1. Locks held together

The three statics are private to `fs/removable.rs`; no other kernel file locks them. Every nesting I found:

| Place | Held | Taken inside |
|---|---|---|
| `enter` :223-250 | RESOLVING, MOUNTED | DEPARTED (twice, one after the other); heap |
| `resolve_task` publish :899-904 | RESOLVING | SESSION_LOCAL (`volbind::attach` asks who is signed in; let go before the next), volbind's INST with a serial line printed inside it, then MOUNTED |
| `not_clean` :1065, :1066 | RESOLVING alone, then MOUNTED alone | USB registry (`disk.here()`) |
| `unfinished` :1051, `remount_held` :1085 | MOUNTED | USB registry, the block layer's device records, sysdisk STATE (`left_out`) |
| `remtrash_at_mount` :1002 | FIRST_MOUNT (may last over the condition) | MOUNTED |

From outside, a caller may already hold a lock:

- `free_chain` calls `not_clean` with the FAT volume lock held (`fs/fat.rs:4084`): volume lock, then RESOLVING or MOUNTED.
- Quarry's comment (`video/quarry/ops.rs:638`) gives MODEL, MARKS, MOUNTED.

All other sites take one list alone, and copy it before they do disk work. `flush`, `settle`, `eject`, `resolve_duplicates` and
`volbind::detach` run with none of the three held, so nothing takes the FAT volume lock under a list.

**One order holds at every site I read:** FAT volume lock, RESOLVING, (SESSION_LOCAL, volbind INST), MOUNTED, DEPARTED, with the USB registry
and sysdisk STATE innermost. volbind does not call `removable` from inside its table. `Tracked` tells `mountcache::changed` after its
lock is let go, and that is one atomic add. SR10535's sentence that only `enter` and the end of a check hold both lists agrees with the code.

**Serial lock:** the only print inside a hold is volbind's `attach` line. I did not read the serial path for a way back into these lists.

**Pump task:** the order is the same whichever task runs `service()`, so two at once cannot block each other through it.

**Interrupts:** the order does not cover one case, F83.

## 2. `enter`, two reconciles, and a check that ends

- **In both lists, or in neither:** not for a reader that asks RESOLVING first. `resolve_task` adds to MOUNTED and removes from RESOLVING
  under one hold of RESOLVING. A reader of MOUNTED alone sees the volume once, from its publish.
- **A name another holds:** no. The names of both lists are read and the entry is made in one hold. `resolve_task` keeps the name it was given.
- **One disk listed twice:** no. `enter` answers `None` when the disk is in either list.

What remains is around `enter`, not in it: F80, F81 and F82.

## 3. `left_settle`: can a process stay listed for ever?

**Yes, in one case.** A task that ends by a fault or out of memory has its locks released (`sched.rs:8892`, `sync::release_task`), so
the next pass succeeds. That line does nothing for `Exit` and `Kill`. If a killed task ends while its own `lp` guard is still on its
stack, nobody releases it, and `try_lock` fails until a restart. I did not find a path that does this; I did not look at every one.

Cost of such an entry:

- Per pass of `service()`: LEFT taken twice with interrupts masked, a small allocation, one `try_lock`. No wait and no print.
- Its memory and open files stay until a restart. Its file locks do not: `reset_session` clears them, because the entry is not "in a call".
- It does not hold up Log Out, Restart or the next program. `is_left` compares the process itself, not its number.
- Nothing says so. The earlier line about files that stay open is gone. One line, once per process, after some seconds would be enough.

Two settles at once do no harm: the second finds no files, and `freed.swap` lets only one free the memory.

## New findings, all low

**F80. A stick is visible before it is bound to the session** (`reconcile` :351-356 and :369-374).
`enter` lists it, then come a serial line and a notice, and only then `volbind::attach`. A medium with no instance answers `Ok(())` to
everyone (`fs/exfat.rs:237`; `fs/vfs.rs:5601-5611` answers `None`, no refusal), while an unbound one refuses "anon". So for that moment volbind refuses nobody. The window existed
before, but was shorter. `resolve_task` does it the right way round. Cure: attach inside `enter`, before the push.

**F81. A stale second `reconcile` can undo a newer one.** Only when two run at once, around a pump or worker restart.
- It reads EJECTED at :318 and lists at :351. `enter` asks neither EJECTED nor `disk.here()`, so a stick that the other pass listed and
  the person ejected in between can come back after Eject.
- Its `live` list is read at :260. A stick that arrived later and was listed by the newer pass is dropped at :279 as "system-disk", and
  stays away until the USB registry changes again.

Cure: `enter` asks EJECTED and `disk.here()` too; the detach drops a disk that is still there only if it is the root's; or one `reconcile` at a time.

**F82. A pulled stick can take the binding of the next one** (older than this delta). The binding's key is the registry index, not the disk.
Stick A is pulled during its check; stick B arrives at the same index and is mounted and bound before A's check ends. `resolve_task` still
publishes A, the next `reconcile` sees A gone and calls `detach` for the index (:306), and B has no instance from then on. As in F80,
volbind then refuses nobody on B until it is plugged in again. The wait of 1,000 ticks between two tries (:895) gives time for it.
Cure: `resolve_task` does not publish a disk that is not `here()`, or the key carries the attach number.

**F83. A task can be switched out while it holds one of these lists** (older class, as SMOLNETSTACKHANG). `timer_preempt`
(`sched.rs:5523`) defers only for the preempt-off count, and `sync::Mutex` does not raise it. A caller on the same core that runs with
interrupts masked would then spin for ever on a holder that cannot run. `enter` now holds two lists over several allocations, which makes
the hold longer. That a Linux file call reaches `bind` or `not_clean` masked is from my earlier reviews; I did not read it again here.
Cure: run these short holds under `preemptoff::scoped` or masked, as volbind's `table` does.

## Not read

- The serial print path, the heap lock and every holder of SESSION_LOCAL, for a way back into `removable`.
- Quarry's own nesting beyond its comment, and every caller of the mount table's `bind`.
- Every way a killed Linux task can end while it holds `lp`.
- Any serial log: none exists for these three commits as far as the ledger says.
