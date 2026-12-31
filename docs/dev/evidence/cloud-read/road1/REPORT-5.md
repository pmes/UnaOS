CONSISTENT: inside `with_unafs_loop` the two rules never disagree. But rule 1 does not reach the road beside it, `ticket_take`: **the drawing task SAVING behind a long save stands still for 1.5 s, not 0.1 s.** The join did not make that hole.

Tree 784f0d99f, by reading only. Paths under `unaos/crates/kernel/src/`; bare line numbers are `fs/unafs.rs`. "Drawing task" = the task that paints the screen. "Ticket" = the right to save, one task at a time.

## The answer, for the storage builder
1. **Keep from rule 1:** one clock for the drawing task over everything it waits for in one call: ticket, lock and controller together 100 ms, not 100 ms each. Give that clock to `ticket_take` (4717, called at 4837 and 5249) too: that closes the hole.
2. **Keep from rule 2:** the ticket's clock starts at the first wait and is never restarted; a lost race is not a try. Your wait for the controller does not replace this: it is another thing to wait for. Order: **ticket first, then controller.** The other way round, a save holds the controller while the ticket's owner needs it.
3. **May drop:** counting a busy controller among the 8 tries for saves (you hold it), and the closed gate among them (your own rule). Not for reads, which still meet a busy controller. Watch one sum: a save that tries for 25 s with the ticket in hand leaves readers and Linux calls 5 s of their 30; two such saves in a row and they are refused.

## The paths
| Asker | (i) another reader has the lock | (ii) a long save has the ticket | (iii) paused volume, gate closed |
|---|---|---|---|
| **Drawing task reads** | Rule 1. Spins, not masked, at most 100 ms, then Busy; for the next 100 ms refused at once (`video/renderwedge.rs:251-257`) | **Both apply, rule 1 wins:** sleeps in 1 ms steps, Busy at 100 ms (4706). Not a failed try. But 100 ms for EACH hold, see F2 | No wait: answered from the last saved state. When the reopening is due it does that itself, within its 100 ms |
| **Drawing task saves** | Rule 1, twice: a new 100 ms for each of the two holds (4856 and the flip) | **NEITHER rule: 1.5 s**, then Busy (4601, 4717-4729). If the ticket comes just before, the holds are added | 8 tries, about 10 ms, Busy |
| **Linux call reads** | Neither. **Spins masked; no end** on stick and SD; on AHCI/NVMe 1.5 s if one command hangs (`renderwedge.rs:228-235`) | Rule 2 in name only: it is masked, so Busy at once (4709). `diskwait` then asks again every ms, 30 s in all, then EAGAIN | Answered from the saved state; data still needs the disk |
| **Linux call saves** | As its read | Busy at once from `ticket_take` (4726), then as its read | 8 tries in microseconds, Busy, asked again each ms up to 30 s; normally goes through at the reopening after 1 s |

An ordinary kernel task (not masked) is the one rule 2 was made for: up to 30 s for the ticket. For the lock it gives its core away, without a limit.

**What was looked for**
- *Both apply and disagree:* none. A drawing task that loses the race leaves at 100 ms (1098) and is not counted; its Busy is silent, no `[render] wait-timeout` line.
- *Neither applies:* two. The drawing task's save (above), and its first mount of a volume, which takes the ticket the same way (5249).
- *A clock restarted by each lost race:* not in the loop; `lost()` sets it once (4697). Beside it, yes: see F3.
- *A wait made endless by the join:* none. One was endless before and still is: `Held` (1094) goes round without looking at any clock, for the drawing task too. It needs a lost race for the lock every time, so it is improbable there; one `turn.over()` ends it.

## (a) The rules as the code has them
**Rule 1.** The drawing task is known by its NAME beginning with "render" (`drivers/diskcmd.rs:476-485`), except during an install (`patient`). Bound 100 ms (`:66`, `renderwedge.rs:113`), from the start of `with_unafs_loop` (1075); it also ends as soon as any AHCI or NVMe disk has been out for 100 ms (`:215`). Then Busy.
**Rule 2.** Lost race = the ticket was free when asked, and taken by another when the lock was in hand (`Taken`, 962, 1097). Clock: from the first wait or loss of this call, running through everything after it. Bound 30 s for a task that may sleep and does not draw; 1.5 s for all others (4589-4602).

| Budget | Ticket wait and lost race | Wait for the lock |
|---|---|---|
| 8 tries | not counted | not counted |
| the 2 s beside them | the wait is taken out (1081) | counted, but looked at only after a failed try |
| 20 s of a save | not counted (`diskcmd.rs:252`) | not counted |
| the drawing task's own 100 ms | counted in the loop, **not in `ticket_take`** | counted |
| 30 s of a Linux call | counted, from its first Busy (`fs/diskwait.rs:56-61`) | counted, but looked at only between two asks |

## Findings
**F1 HIGH, READ.** The drawing task's save, as above. It was 1.5 s before the join as well; the join raised everybody else and left this as it was.
**F2 MED, READ.** "One bound" is one per hold, not per frame. A file read takes two holds or more (3597, 3615, up to 3 rounds). After a refusal at the LOCK the next ask is refused at once; after a refusal at the TICKET nothing is remembered, so ten asks in one frame are ten times 100 ms. `RUNS2.txt:628-629` shows the kind of stall: ticket held 3 s, drawing task away 2.9 s. That run is from BEFORE this merge, so it does not prove the number now. Cure: remember a ticket refusal as `REFUSED_AT` does.
**F3 LOW, READ.** Where the 30 s begins again: the mount's own `ticket_take` (5249), each round of `bind_now` (6512), once after a disk reset (1074), and each hold of a file read. All have an end (about 60 s for a first mount), but "one clock for the whole call" is true of the loop only. `bind_now` also still charges the wait to its 2 s (6505, 6519).
**F4 MED, PARTLY READ.** Rule 2 lengthens rule 1's waits by a side road: a task that waits 30 s for the ticket while holding a lock the drawing task spins for stops the screen. Its builder knew and avoided it for the folder windows (`video/quarry/livedir.rs:456`). The settings' save lock has its own limit, 1 s (`prefs.rs:3643`), ten times rule 1. I did not search the other locks.

## (c) The untested half
`tests ticketwait` is in `arch/x86_64/linuxabi/namewit.rs:137`, its work in 4607-4647. Another task holds the ticket for 3 s; one read by an ordinary task must be Busy under the old rule and, under the new one, be answered after at least 2 s. That is only "waits longer than 1.5 s". **Left out:** the lost race itself (`Taken` need never happen), "not counted", "one clock", the drawing task, a masked caller, every save.
**The missing test:** a test hook between the wait and the lock (as `kat_inject` does for reads) lets another task take the ticket at exactly that moment.
1. Twelve losses in a row, 5 ms each: the read is answered, with no failed try counted. (Counted as before, it would stop at eight.)
2. Losses without end, the bound set to 2 s for the test: Busy at about 2 s, not later.
3. The same as the drawing task (`as_render`): Busy at about 100 ms.
4. A SAVE as the drawing task, ticket held 3 s: Busy at about 100 ms. **Fails today, at 1.5 s.**
5. A masked caller: Busy at once.

## (d) F1 to F3 of REPORT-4 at this tree
- **Masked spin: SAME.** `renderwedge.rs` is unchanged.
- **Instant refusal for a one-core reason: SAME for masked callers, so for every Linux call** (4663-4667). BETTER for ordinary tasks: 30 s instead of 1.5 s, and lost races are free.
- **No queue: SAME.** Still whoever asks at the right moment. Patience hides it better, it does not order it; a waiter that sleeps 1 ms still loses to one that is awake.

**About the sources:** at this commit `RUNS2.txt` has no part headed "FOR THE STORAGE BUILDER"; I used its last part, "Merges of 2026-12-31" (lines 647-654), which describes this join and says "not booted". Not read: the aarch64 side, and whether each settings save really runs on the drawing task (`video/launcher.rs:841` is one candidate).
