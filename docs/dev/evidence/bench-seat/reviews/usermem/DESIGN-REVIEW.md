# Review: DESIGN-USERMEM.md at 533cb9821

All of it is by reading. Nothing was built or run. Paths are under `unaos/crates/kernel/src/`; `L/` = `arch/x86_64/linuxabi/`.
Sizes marked (est.) are my arithmetic, not measurements.

**VERDICT: BUILD WITH THESE CHANGES (list at the end).** The frames rule is sound. The design leaves out the kernel heap, and with
the heap left as it is the design neither lets a program open during a build nor keeps the kernel alive.

## 1. The claims
**(1) True for the frames pool.** `global_room` = `(f - K - H - P - x) / 2` (usermem.rs:245-252). Linux asks page by page, slotless
(L/vm.rs:206), so it stops when `f - K - P` is about `H`. Two additions:
* The heap is a second pool with the same rule. It is a fixed 256 MiB on x86 (allocator.rs:40).
* Not every frame is an ask: kernel surfaces `mint(SLOT_NONE)` (video/wm.rs:34593) and the login key run (keyring.rs:71) take frames without one.

**(3) True, and it understates the case.** Native asks go through the same `global_room` (usermem.rs:276).

| native ask | where | with Linux at half of the frames |
|---|---|---|
| window surface | video/wm.rs:34689 | ENOMEM; card "X needs more memory" |
| pacing copies | video/wm.rs:35411 | refused; line only; the window presents without a shadow |
| program image and stack | arch/x86_64/elf.rs:459 | refused; "could not open" |
| heap growth | arch/x86_64/memory.rs:4437 | sbrk ENOMEM; the program may end itself ("ran out of memory and closed", usermem.rs:700) |
| thread stack | arch/x86_64/syscall.rs:9017 | the program supplies the ring-3 stack from its own heap; the kernel stack is kernel heap (sched.rs:2747), not an ask |

**The card may not appear at all.** Every slotless refusal shares one 30 s stamp, `LAUNCH_CARD_MS` (usermem.rs:646-649). A refused Linux
page (L/vm.rs:209) takes it, so a slotless launch refused in the next 30 s shows the person nothing.
The Linux card is also posted when `give_back` then succeeds (L/vm.rs:346-348): a false alarm. Slotless refusals are always `first`
(usermem.rs:633), so each one also writes a serial line, from inside the page fault.

**The same fault is in the heap, and the design keeps it** ("The heap pool keeps today's rule for everyone").
* Each Linux process takes its first 96 MiB from the kernel heap (L/vm.rs:46, 230-243, 346) until the heap's room is 0.
* Launching a native program first asks the heap for the whole file: `image_copy_charge` (usermem.rs:835-841, called at
  arch/x86_64/syscall.rs:30979, shell.rs:6733, video/deskprog.rs:473).
* With F heap bytes free at the start and h taken by Linux, the room is (F - 2h)/2. cargo plus rustc may take 192 MiB between them.
  For any F a 256 MiB heap can have, the room reaches 0.
* So once the frames rule is changed, a program still cannot open during a build. Test 2 (STAT.ELF) should stay red if the Linux load
  includes two processes past 96 MiB. This does not depend on the RAM size and applies today.

## 2. Arithmetic

| pool | R | Linux at most (no native holdings) | native floor R/2 | full-screen Retina windows with copies in R/2 |
|---|---|---|---|---|
| 4 GiB | 512 MiB | 3,584 MiB | 256 MiB | 4 |
| 6 GiB | 768 MiB | 5,376 MiB | 384 MiB | 6 |
| 8 GiB | 1,024 MiB | 7,168 MiB | 512 MiB | 8 |
| 16 GiB | 2,048 MiB | 14,336 MiB | 1,024 MiB | 17 |

The builder's table is right for its own pools. What one more window costs, in whole granules (wm.rs:34587):
* 1920x1200: 8.8 MiB, takes 10; with two copies 30 MiB.
* 2880x1800: 19.8 MiB, takes 20; with two copies 60 MiB. A resize holds old and new together for a moment.
* A program's image, heap and stack: at most its 64 MiB window (una-abi/src/lib.rs:1205). Worst case for one program: about 124 MiB.

**In frames, R is enough**, also at 4 GiB (two worst-case programs). Sign-in needs at most a 64 MiB run (una-abi/src/lib.rs:1725),
and `kdf_take_run` takes the new run before it frees the old one (keyring.rs:71-85). By then sign-out has asked the build to end.
Kernel frame takers do not ask, but the R/2 that natives may not touch covers them.

**In the heap, R covers nothing.** These come from the 256 MiB heap, not from the frames pool:
* Linux page tables (L/mod.rs:149 -> arch/x86_64/memory.rs:333)
* each space's set of frames (L/mod.rs:119)
* the copy-on-write counts (L/cow.rs:38) and the kept-page maps
* kernel windows' surfaces, such as Activity (video/activity.rs:330)
* DMA (frames.rs:19), kernel stacks, pipes, file buffers

**The kernel can be starved by ring 3 and stop.** `alloc_page_frame` asserts (memory.rs:336). `Vec` and `BTree` growth in the fault, fork
and unmap paths is infallible, and a failed allocation panics (main.rs:2359 says so). Bookkeeping (est.): 8 bytes of table and about 14 of
set for each page held. A fork adds 8 + 14 + about 19 of counts, plus a 16-byte list entry in a doubling `Vec` (L/cow.rs:97-116).

| one Linux process of | own bookkeeping | one fork adds |
|---|---|---|
| 3 GiB | about 17 MiB | about 47 to 55 MiB |
| 5,376 MiB (6 GiB pool) | about 29 MiB | about 86 to 102 MiB |
| 7,168 MiB (8 GiB pool) | about 39 MiB | about 104 to 120 MiB |
| 14,336 MiB (16 GiB pool) | about 77 MiB | about 207 to 239 MiB |

That is out of 256 MiB which also hold the desktop and up to half of the free heap in Linux data pages. The fault exists today on large
machines; the proposal nearly doubles its reach. **This is the worst hole: a build program that forks can stop the whole machine.**

## 3. First touch, and who dies
* **Native grants are backed, not promised.** sbrk maps every page inside the call (memory.rs:4446-4461), the loader maps image and stack
  before the program starts (elf.rs:480-505), a surface is minted whole (wm.rs:34690). Until then the bytes are pending and count against
  everyone (usermem.rs:280). Linux cannot make a native program's touch fail.
* So "no native program is ever ended for a Linux one" holds in the kernel's sense. Two limits belong in the text: a native program refused
  growth may end itself, and a grant counts bytes, so a run can still fail for shape (wm.rs:34691).
* **The Linux victim is whoever touches next.** cargo or the linker may die for rustc. If the root program dies, the run ends
  (L/mod.rs:954, 978-982) and the build is lost with a misleading reason.
* **Rule to use:** end the Linux process with the most resident pages (`asp.pages()`, kept beside `ProcInfo` as an atomic so no `lp` is
  locked); on a tie, the newest. The toucher waits as for a busy disk, with `lp` given back (L/vm.rs:796-821 has the form), bounded. If
  nothing came free, the toucher ends. Frames return only through `gc` after a settle of 50 ticks (L/proc.rs:276), so the wait must
  outlast that. rustc then ends with signal 9 and cargo reports it; the terminal names the program that was ended and what it held.
* **A gap:** a page touched inside a system call does not take the kill path. `copy_in` / `copy_out` fail and the program reads EFAULT
  (L/vm.rs:456-470, L/sys.rs:497). Record the refusal as `vm.disk` does for the disk, and use the same victim rule.
* ENOMEM at mmap/brk/mremap is a hint only: several maps that each fit can together not fit. Exclude PROT_NONE reservations.

## 4. Kept pages for native asks
Locks on the native-ask path: sbrk holds the global `XWIN_SBRK_LOCK` (memory.rs:4412); the pacer holds the shadow and mirror locks, masked
(wm.rs:35400-35411); a surface, an image and a KDF ask hold none. Then `BUDGET` -> heap or `FRAMES`.
Locks on the drop path: `CACHE` -> `REFS` (pages.rs:116, L/cow.rs:72) and `CACHE` -> heap; after `CACHE` is dropped: `REFS`, `FRAMES`, `BUDGET` in turn.
* **No inversion found.** `CACHE` is never held while `BUDGET` is taken (`pool_alloc` is outside it, pages.rs:202).
* **No lock across disk I/O found.** Kept pages are clean, and the file system is asked outside `CACHE` (pages.rs:166, 171, 187, 191).
* **Dropping needs memory.** `take` builds two `Vec`s and grows `out` under `CACHE` with interrupts masked (pages.rs:111-118, 151-152). With
  the heap empty that panics while holding the lock. Use a fixed `[u64; 256]`.
* **It is slow while masked.** Each call sorts the files and walks past every mapped page, taking `REFS` for each (pages.rs:116). A mapped
  301 MB library is about 77,000 lookups for each MiB given back. Bound the walk and keep a cursor.
* Do not reclaim under the sbrk lock: drop it, give back, take it again, read the break again. The pacer should not reclaim at all.
* Retry before `um::refuse`, or the person gets a card for an ask that then succeeds.
* Pages given back are scattered 4 KiB pages. They help an sbrk, not a surface; for surfaces the whole-granule rule does the work.

## 5. Fork and copy-on-write
The child's possible copy is not counted (L/cow.rs:83-121), and need not be: for fork and exec it is almost all thrown away. But:
* vfork runs as this fork (L/proc.rs:403-415), so a large rustc starting a linker pays the whole heap cost in section 2.
* At a write with the pool gone, `cow_break` answers `None` (L/cow.rs:135) and the writer gets SIGSEGV with no reason (L/vm.rs:849). The writer
  may be the parent. This path needs the same ending and sentence as first touch; the design names only `vm.rs:877`.

## 6. Accounting holes

| what a Linux process causes | charged? |
|---|---|
| data pages, private file pages, MAP_SHARED pages, kept pages, ELF pages mapped by VMA | yes (L/vm.rs:201-245, L/pages.rs:202) |
| page tables, frame set, copy-on-write counts, VMA list | **no**, kernel heap |
| pipes: 64 KiB each (L/fd.rs:13), 256 descriptors a process, 16 processes | **no**, kernel heap; MiB to tens of MiB |
| a write's buffer, up to 1 MiB and infallible (L/sys.rs:492-496); write-back runs of 1 MiB (L/vm.rs:621); 256 KiB file pieces | **no**; short-lived |
| kernel stacks, 64 threads and 16 processes (L/thread.rs:33, L/proc.rs:16) | **no**; about 3 MiB |

None of these is a way past the frames reserve. All are ways into the heap.
**The books:** `Grant` does not carry who asked. `Pacer` and `Linux` both have `class = None` (usermem.rs:69, 77, 295), so `settle` cannot raise
`HL`. Add a field. `room()` (usermem.rs:492) must use the native formula.

## 7. aarch64
With `HL = 0` the native formula is `(f - K - H - P - x) / 2`, today's to the byte with the same clamp, and the second term is off.
**The claim holds**, if every ask that is not `What::Linux` takes the native branch and the test limit (usermem.rs:249-250) stays in front of
both. The text "under 1 GiB R = T/2" concerns Linux only. The host table should include the clamped cases.

## 8. The person
* **Posting needs no memory:** fixed buffers and a fixed queue of 12 (usermem.rs:650, video/notify.rs:113, 157). **Showing it does:** `drain`
  builds `Vec`s and `String`s (notify.rs:254-289). I did not trace the card's drawing. Drawing must be fallible, or have its memory at boot.
* A card title holds 32 characters and a line 56 (notify.rs:34-35). "<program> is using almost all memory" fits only a name of 5 letters
  or fewer. Put the figure on the second line.
* The terminal line goes through `out_push`, which grows a `Vec` (L/fd.rs:121-124).
* Say it before the end, not at it: when Linux free room falls under about R/4, once a run, again only after it has recovered to R/2.
* **Stopping the build:** Ctrl-C in its terminal, or sign out. Setting the kill flag allocates nothing, but `end_for` does (L/mod.rs:1324,
  1328, 1336). **Activity cannot do it:** its list is the native table (video/activity.rs:138-141, syscall.rs:29755-29763) and its window needs
  a heap surface. The card should carry a "Stop it" button that sets the run's kill flag.

## 9. Alternatives
* **Half rule plus one session raised by the person:** native asks still read 0 unless `HL` is taken out of them. It adds a question the
  person cannot judge. No.
* **A fixed budget set by the person:** predictable, but it is a setting for something the machine can work out. Later, perhaps, as a cap.
* **Reserve sized by what the desktop has used:** a small past use gives a small reserve just before the person opens more. No.
* **What I would build:** the proposed fixed reserve, for its simplicity and because no order of asks breaks it, with Linux out of the kernel heap.

## Required changes
1. **Linux data pages never from the kernel heap** when the frames pool has a source: `alloc_frame` (L/vm.rs:230), `HEAP_SHARE` (L/vm.rs:46).
2. **Linux page tables from the frames pool**, charged to `HL`, fallible: `new_table` / `clone_table` / `leaf_slot` (L/mod.rs:149-208), not
   `alloc_page_frame` (memory.rs:333).
3. **Bookkeeping by page off the heap, or bounded and fallible:** the frame set (L/mod.rs:119), `REFS` (L/cow.rs:38), the lists of `fork_cow`
   (L/cow.rs:97) and `leaf_range` (L/vm.rs:520). A spare PTE bit can say "ours", and a flat count array for each pool page can replace both
   trees. Until then, refuse Linux growth and fork with ENOMEM while free heap is under a floor (64 MiB to start).
4. **`HL` in the books:** `Grant` carries "Linux" (usermem.rs:77, 295); `settle` and `release_body` move `HL`; `room()` uses the native formula (usermem.rs:492).
5. **Victim = the largest Linux process**, the toucher waits with no lock; the same for the copy-on-write write (L/vm.rs:849) and for a page
   touched inside a call (L/vm.rs:456).
6. **`give_back` without allocation and with a bounded masked walk** (L/pages.rs:111, 150); native callers retry holding no lock
   (memory.rs:4437-4442, wm.rs:34689) and before `refuse`.
7. **Linux refusals off the launch card's stamp**, and said only when final (L/vm.rs:209, usermem.rs:646).
8. **The whole-granule check inside `FRAMES`** (frames.rs:198), as a page call of its own for Linux. A count of whole granules does not promise
   a run of consecutive ones; test 5 should also state the largest run.
9. **The low-memory card** before the end, with a stop button, text within 32 / 56 characters, drawn without needing new heap.
10. **Tests to add:** two Linux processes past 96 MiB each, then launch STAT.ELF; a Linux process at the limit that forks 15 times (the
   kernel stays up, fork answers ENOMEM); a small process touching at the limit beside a large one (the large one ends).

R itself, `max(512 MiB, T/8)`, and R/2 for natives: keep.

## Not read
The aarch64 callers beyond a search; how a card is drawn; the ring-3 desktop program's own memory use; UnaFS's internal buffers; socket
buffers; `remap.rs` past mremap; the rest of the personality beyond the places cited; the sign-in path after the key run. Heap use of
the desktop at rest is not known to me, so how close the 6 GB guest is to the panic today is not stated.
