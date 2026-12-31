# Review: a558cd4f7 + bfaafab93 (exec-selfhost), read at bfaafab93

Reading only. Nothing was built, booted or run; the author's boot lines were not reproduced. Paths: `K/` = `unaos/crates/kernel/src/`,
`L/` = `K/arch/x86_64/linuxabi/`, `U/` = `unaos/libs/fs/unafs/`.

## Verdicts (into the tree that runs the self-build)

| | Verdict | Why |
|---|---|---|
| A, H9 ticket wait | **yes, with cures** | Bounded, no lost wakeup, no deadlock found. But a reader still gets "busy" when commits come back to back (M1), and Linux programs do not use the new wait at all (M2). |
| B, name cache | **yes, with cures** | I found no road that changes a name and leaves a wrong answer standing. Cures: a disk error kept as "permission denied" (M3); `tests listbusy` (M4) and the crate's contract test (M5) go red by reading. |
| C, folder window | **yes, with cures** | H1 first: the task that draws now repeats its slow reads for as long as the disk is busy. |

Counts: HIGH 1, MEDIUM 7, LOW 9.

## HIGH

**H1 (C). The drawing task stands still again and again while the disk is busy.**
`K/video/quarry/livedir.rs:299-316, 321-337, 493-502, 529-555, 1182-1196`; `K/fs/unafs.rs:4526-4540`; `K/drivers/diskcmd.rs:228-234`.
- The service pass runs on the task `render` (`K/main.rs:1607`, `:6936`). For it the ticket bound is still 1.5 s for each volume call.
- `read_paths` does not stop at the first busy answer. It goes on through every planned path (up to 16, `live.rs:195`), then the parent (549), then `pre_read` (497-500). `sidebar::refresh` runs before it (494).
- Each of these can cost 1.5 s or more. Then there is 1 s of rest (507) and it begins again, because `SEEN` is not moved (333).
- Before, one failed pass was installed and marked seen. It came back only when the namespace number moved. A build moves that number often, so the cost is not all new, but now it also repeats without any change.
- A person meets it as a desktop that moves for about one second in every four or more, with a folder window open during a slow commit.
- Cure: leave `read_paths` at the first busy answer and skip `pre_read` then. Let the rest grow (1, 2, 4, 8 s). Better: do these reads in a task that is not the drawing one.

## MEDIUM

**M1 (A). The cap of 8 attempts still says "busy" beside many writers.** `K/fs/unafs.rs:909, 1052-1076, 936`.
The wait time is taken out of the 2 s budget (1053), but the attempt count is not. A reader that sees the ticket free, and finds it taken again under MOUNT (936), has used one attempt. Eight such losses give `Busy`, possibly within milliseconds of waiting. There is no queue between readers and writers. A build that commits back to back is that case.
Cure: do not count a restart whose only cause was `ticket_foreign()`; bound the whole call by one clock instead.

**M2 (A). The new wait does not apply to a Linux program's own call.** `K/fs/unafs.rs:4531, 4584-4587`; `L/sys.rs:503-505`.
Linux calls run with interrupts off, so `pause()` answers false and the caller gets `Busy` at once. They wait in `diskwait::run` (30 s, `K/fs/diskwait.rs:19, 45-63`), as before this commit. H9 helps kernel tasks that run unmasked. The test is such a task, so its PASS says nothing about rustc.
Effect on B: while any commit is under way, `kept()` and `look()` get Busy at once, and `of()` goes the long way through `ask()` without keeping the answer (`L/names.rs:203, 209`). Correct, but the cache is out of use just when the disk is busiest.
Cure: say this in the text of SR10885, and put `kept`/`look` inside `diskwait::run`.

**M3 (B). A read error can be kept as "permission denied" for the whole session.** `L/names.rs:210-224`; `K/fs/unafs.rs:7245, 7354, 7371-7376`; `K/fs/vfs.rs:2274-2278`.
If the record of a folder above cannot be read while the rights are worked out, the result is a Doubt. `authorize_read` answers Denied for it, `ask()` returns -13, and -13 is a kept answer (215). It then stands until an object of the chain changes. The old code kept it too, but only until the next commit.
A build meets it as EACCES on one file, again and again, after one passing disk error.
Cure: keep -13 only when `effective_row` was not a Doubt; `look()` can return that beside the chain.

**M4 (B). `tests listbusy` goes red, by reading.** `K/fs/listbusy.rs:24-34, 68`; `L/sys.rs:231-234, 255`; `L/names.rs:209-211`; `K/fs/vfs.rs:4911-4915`.
The test wants 4 names AND 4 calls of `ask_meta`. `stat_meta` is now answered by `look()`, which never calls `ask_meta`, so the count is 0. The injected busy sits in `vfs_busy`, which `look()` does not pass, so the test no longer meets a busy entry either. This holds when the person's home is on the native volume. The test is in the lanes `selfbuild` and `selfbuild-kernel`.
Cure: inject the busy answer inside `look()` as well, and count asks in both roads.

**M5 (B). The crate's own test goes red, by reading; it was not run.** `U/tests/contract_api.rs:98, 201, 1089-1138, 1197-1199`; `U/tests/change_number.rs:41-48`.
`child_of` was added to the class table and the count, but not to the list `reads()`. The test `every_read_on_a_non_settled_instance_answers_the_committed_tree` requires the two sets to be equal ("every Read entry point has its call here"), so it fails.
Also, the cache rests on "a folder's number moves with each change of its names". The host test for `change_of` covers write, truncate, times and unlink of a FILE. It has nothing for the parent folder, rename, rename over, rmdir, attributes, or the 16384 overflow.
Cure: add a `child_of` call to `reads()`, add those steps for the folder's number, and run the crate's tests.

**M6 (C). One busy folder holds the whole window.** `livedir.rs:506, 482-484, 531-535, 332, 1192`.
`BUSY_AT` is one word for every path of a pass. An expanded row on another disk that stays busy (a stick) makes the pass drop the good answer about the open folder too. New files do not appear, and a folder that is really gone is not noticed. A navigation waits in the same way for any tree row in its plan.
Cure: keep busy per path. Install the paths that answered, and keep the old rows only for the busy ones.

**M7 (C). "Never jumps to the parent" holds for busy only.** `live.rs:584-587`; `livedir.rs:285-286`; `K/fs/vfs.rs:5689-5691`.
Only `Backend("busy")` counts. "io", "unafs-read", "unafs-mount" and "unafs-damaged" are still installed as errors, and `relist_cached` then goes to the parent as if the folder were gone. The error text is lost with the jump.
Cure: go to the parent only for `NoSuchPath`. For `is_disk` errors stay, and show the error over the old rows.

## LOW

- **L1 (A)** Bounds add up. One `with_unafs` can wait 8 x 30 s in the worst order (`unafs.rs:1052-1053`), and `of()` makes several such calls (`names.rs:100, 209, 213, 215`). It ends, but not at the 30 s the comment suggests.
- **L2 (A)** Waiters poll every tick (`unafs.rs:4591`). Hundreds of waiters wake together 1000 times a second, and who wins the ticket is chance. A wait queue woken at `TICKET.store(0)` (4736) would cure both.
- **L3 (A)** The save lock of the settings can now be held for a 30 s wait, while others give up after 1 s of spinning (`K/prefs.rs:3631-3650`): "another save is running" will be seen more often.
- **L4 (A)** `slow_commit_leg` waits without a bound for `HAS` and for the ticket (`unafs.rs:4559, 4567`).
- **L5 (B)** At 4096 answers everything is thrown away at once, the folder names too (`names.rs:59-60`). A kernel build with its registry sources names more files than that. Cure: a larger cap, or drop one half.
- **L6 (B)** The cap counts entries, not bytes. A path may be 4096 bytes (`sys.rs:139`) and its chain 16 bytes a step. Usual use is one or two MiB; a hostile program could reach well over 100 MiB of kernel memory. Cure: do not keep paths over 512 bytes, and count bytes.
- **L7 (B)** Clearing the maps (up to about 20,000 entries) runs with interrupts masked under MOUNT or `NAMES` (`names.rs:85, 125`).
- **L8 (B)** One change in a folder drops all names known in it (`names.rs:129-132`), and each question after that reads the whole folder (`fs.rs:4602`). `target/.../deps` changes with every output of rustc.
- **L9 (C)** `nav_now` does not ask whether the window is open (`livedir.rs:1182-1186`; only the install does, 1018). A window closed while the disk is busy leaves the wish pending, read once a second until the disk answers.

## 1. The wait (A)

- **Who may wait 30 s** (`unafs.rs:4526-4540`): interrupts on, a scheduled task, no preempt-off count on this core, and not named `render*`. All others keep 1.5 s, or get Busy at once when masked (4585).
- **What ends it:** the ticket is given back (4736); its holder dies (`release_dead`, 4643-4669); or the bound passes. The waiter does not notice a removed disk or a volume let go; it leaves at the bound or when the holder's commit fails. If `release_dead` cannot take MOUNT in 1.5 s the ticket stays held (4660-4667). From then on every such caller waits 30 s and is told busy, until restart.
- **Deadlock:** the wait comes before MOUNT is taken (1053 before 936), so the waiter never holds MOUNT. I found no lock that a committer needs and a waiter must hold; I did not trace every write closure.
- **Can "allowed to sleep" be wrong?** Yes. A plain `sync::Mutex` does not raise the preempt-off count (`K/sync.rs:72-91`), so a task holding one passes the check and sleeps with it for up to 30 s. Anyone who wants that lock spins. `open_at` navigates under MODEL (`live.rs:4572-4573`) and the drawing task takes MODEL without a bound (`live.rs:1825`). I did not find a caller of `open_at` off the drawing task outside tests, so this is an open point.
- **Input:** on x86 presses and keys are routed in the render loop (`main.rs:6831`), which keeps 1.5 s. I found no volume call in the `hid-pump` loop itself (`K/drivers/ehci/mod.rs:19173`).
- **Lost wakeup:** none possible; the waiter polls and nobody has to wake it.

## 2. What drops a kept name (B)

The rule: an answer is kept with every object of its path and the number of that object's last change (`names.rs:142-161`). It is used only while all the numbers stand (106). Every write of an object's record passes `imap_touch` (`fs.rs:3275`, `2288`), which gives a number never used before in this boot, over all mounts (483-486).

| What changes | What ends the kept answer |
|---|---|
| create, mkdir | the folder is rewritten: `fs.rs:4959`, batch `4816` |
| "no such name", then created by any road | the same: the chain ends at the nearest folder there is (`names.rs:156`), and that folder's number moves |
| unlink, rmdir | parent rewritten (`5266`), object cleared (`5182`, `5280`) |
| rename, both ends | `5396`, or `5400` and `5411`; the moved object too on v6 (`5421`) |
| a folder renamed ABOVE the path | its parent is in the chain, and is rewritten |
| rename over an existing file (the save pattern) | the folder (`5396`/`5411`); the old object is released after it (`5434`) |
| write, truncate, times | the object's own record (`3275`) |
| hard link | not offered: -EPERM or -EEXIST (`L/meta.rs:194`) |
| symlink | none can be made by a Linux program as far as I read, and the walk follows none (as `resolve_path` does not). One in the middle of a path reads as "not there" on both roads |
| chmod, chown by a Linux program | they change nothing on the volume (`L/sys2.rs:129-142`) |
| owner or grant rows of the object or a folder above | attributes in the record: `3275` through `set_attribute` / `5604` |
| a home set aside (sealed) | an attribute on a folder of the chain (`unafs.rs:7549-7588`) |
| mount, unmount, a disk taken or let go | `mountcache::generation()` is compared (`names.rs:102`); a new mount has new numbers as well (`fs.rs:1441`, `1652`) |
| failed transaction, reload, read view | `new_view()` at `fs.rs:2047`, `6055`, `6216` |
| restore of an old version of a file | through `write_inode` (`U/src/versions.rs`, `restore_version`) |
| snapshot restore of the whole tree | I found no such operation |
| fsck repair | I found no call with repair in the kernel, so not on a mounted system volume; its writes were not traced |
| object number used again | ids are given upwards (`fs.rs:3418`, `4836`), and a reused one gets a new number anyway |
| the numbers wrap | 64 bits: not in practice |
| more than 16384 changed objects | the whole view gets a new number (`2273-2275`): everything drops, nothing goes stale |
| native apps, the kernel itself | the same file system object, the same `imap_touch` |

- **Scope:** one cache for the machine, for one person at a time (`names.rs:59, 102`), cleared at each session of programs (`L/proc.rs:153`). Two volumes with equal object numbers cannot be mixed, since change numbers are unique over all mounts.
- **Path forms:** relative paths, `..` and a trailing slash are resolved to one absolute path before the cache (`sys.rs:138-164`). Names are compared exactly, as the volume does (`fs.rs:4606`). I found no chroot.
- **Races:** `look()` takes the chain and the answer in ONE hold of the volume (209), so nothing can come between. On the refusal road and in `runs` the chain is read before and after the question and must be equal (215, 246-249); numbers never repeat, so a change and a change back is seen. Staged changes of another task are not seen: the ticket keeps readers out (`unafs.rs:936`), and `walk` refuses a staged volume (143).

## 3. The hook in the library

`child_of` is a new public function beside `resolve_path`. No existing function changed, so I see no change for the host tool, the installer or the native roads, and no cost on their hot path. It gives `CorruptVolume` for a damaged entry as `resolve_path` does; the cache then keeps nothing and the old road answers. Its doc line should add "while nothing is staged".

## 4. The window (C)

- **For ever?** Yes, about once a second while the answer is busy. No core spins, but see H1.
- **What the person sees:** after a change in the folder, the old rows and no word that they may be old (only a serial line, `livedir.rs:520`). For a navigation, "opening NAME" in the path bar, without end on a wedged disk. A line "the disk is busy" in the window would be right.
- **Told apart?** Busy from gone: yes. A removed disk is not "busy" and keeps its "Removed:" mark (`live.rs:1183-1189`). Gone from damaged: no, not in the relist (M7).
- Reads under the model lock still use `collect` and show busy as an error (`live.rs:1012, 1181-1189`): the first opening of a window on a busy disk.

## 5. The tests

- **`linuxnames`** goes red without its cure. With the old rule the last leg is a miss, so `kept=0`. With the chain check taken out the legs give wrong answers, and the first round requires all 10 to do so (`namewit.rs:126`).
- **`ticketwait`** goes red without its cure: a 1.5 s bound answers busy, so `ok` is false (141). It has one holder and one commit, in an unmasked kernel task. It shows neither M1 nor M2.
- **No leg in `linuxnames`:** rename over an existing file; truncate; grant rows; a sealed home; mount and unmount; reload after a failed transaction; more than 16384 changes; the caps; a lookup beside a writer on another core; a Linux program or native app as the writer (all legs go through the kernel's `MountTable`); the `runs` map (execute bit); a symlink in a path.
- **The three most valuable:**
  1. Rename over an existing file, asked by `stat` and by `runs` (a script replaced by plain text, and back).
  2. Two cores: one renames a folder to and fro and creates and removes a name, the other asks. No answer may be older than the last change finished before the question.
  3. Reload of the volume after a transaction given up, and the overflow past 16384 changes, each with a kept "no such name".

## 6. `L/meta.rs`

- The 8 lines only move the three times of a `Stat` into `times3`, used by `names.rs:177` too. I see no change of behaviour.
- **For information, line 110** (`let now = fs.stamp();`, in `set_times`): it takes the next time of the volume (`U/src/fs.rs:2163-2191`), always later than the last one given, and remembers it as the last. It is used as the change time and for "now". It does not look at the file `id`: unlike `stamp_after` (2195-2204) it does not take the file's own time as a floor on a volume last written by an older build. `stamp_of` does not exist at this sha.

## 7. Guarded files

Not touched. The 13 changed files contain none of player.rs, keymap.rs, una-abi, drivers/xhci/mod.rs, quartzite, bandy, video/text.rs.

## Open points

1. Is there a task other than `render` that reads the volume while it holds MODEL, or another lock the drawing task spins for? If so, A turns a 1.5 s freeze into one of up to 30 s.
2. Does growth of a MOUNTED volume always pass `imap_touch` for the records it moves? Not traced.
3. M4 and M5 can each be settled by one run (`tests listbusy`; the crate's `contract_api` test).
4. The commit text of a558cd4f7 says "not booted" and that of bfaafab93 "not type-checked"; the boot lines and the type check in the claim are from after the commits.
