At 0e28f524b the installer's check is safe to gate on: no false alarm in 17,626 healthy volumes opened by an ordinary mount (one state outside that: Q). Repair on damage freed blocks in use in 0 of 1,388,394 damages, but it is NOT safe while the snapshot-reclaim queue waits: 15 of 44 failed device calls in a snapshot drop, and 681 of 681 one-bit cases by "accept", ended with live blocks freed (Q).

# Fourth read: the cures since ad223a026

All counts are RUN (host tests); READ is marked. Nothing booted, nothing of theirs changed. Not opened: `evidence/finetimes/`, ledgers, commit
messages, the other reader's probes. Probe texts and outputs are in `round4/`. Runs, each with a source tree and a cargo target of its own:

| run | source tree | target folder | test files from |
| --- | --- | --- | --- |
| my probes, now | worktree `r4/tree`, HEAD 0e28f524b | `tgt-r4` | adv, adv2, adv3, hook, cases, cases2, sweep2: my round 3 (0d33323653, unchanged); healthy, queue, queue2, flips: this commit |
| the new probes, before | `git archive` of ad223a026 | `tgt-r4-a22` | this commit (n1 left out: it needs the newer `Ways`) |
| old-form images | `git archive` of f5de93a1c0 (no times trailer), 654f6ff8f, c14c138ce, ad223a026 | `tgt-r4-mk-<sha>` | `mk_main.rs`, `gen.rs`: this commit |
| FAT; hook check | `r4/tree` | `tgt-r4-fat`; `tgt-r4-hook` | my round 3 |
| the suite | `git archive` of 0e28f524b, only this crate, dev at opt-level 2 | `tgt-r4-ws` | theirs, 0e28f524b |

## 1. False alarms (healthy.rs)
Each volume is mounted and checked, repaired, changed (make, write, rename, attribute, times, delete) and checked again. None was called unclean, in
doubt or damaged; none refused a change (only "no space" on full ones); no repair was held, gave a block back or changed what reads.

| shape | volumes | shape | volumes |
| --- | --- | --- | --- |
| random writers, versions 3 to 7, with and without holes | 5,965 | grown; cut off while growing or changing version; copied | 450 |
| written by four older crates, then also changed by this one | 1,600 | enciphered; with a key slot | 150 |
| power cut in 8 ways, half of the last writes lost in 4 | 8,826 | an inode block filled to every length (84,000 inodes) | 280 |
| full, and worked on while full | 300 | huge folders (to 60,000 names); inodes in no folder | 55 |

## Q. The waiting reclaim queue: which road (queue.rs, queue2.rs)
* **My 85** were writable instances (just formatted, or `UnaFS::mount`). The queue waited because my writer called `snapshot_drop_enqueue`, whose
  contract is not to drain. The check ran in that same instance: 85 of 85 unclean, since its walk leaves queued blocks out. `fsck(true)` in the
  same instance gave the 42 blocks back, left the queue, said clean. **The next `UnaFS::mount`** drained the queue: that is the second freeing.
* **An ordinary mount instead: their reader is right.** It drains; the volume is clean; `fsck(true)` then gives back 0; nothing is lost.
* **A cut inside the drain: 0 of 280.** Power cut after every write of the mount's drain and of a whole `snapshot_drop`, disk half empty and full, with and without
  the last flush half lost: the next mount never returned with a queue, nothing was freed twice.
* **`mount_view` does not drain**: after a cut inside a drop, 150 of 150 are called unclean there, 0 of 150 by a mount. It refuses `fsck(true)`.

So: **REACHABLE ON AN ORDINARY MOUNT, but not by a cut drain.** Two roads:
1. **A device call fails inside `snapshot_drop` and the instance lives on** (standing Settled). One failing call: 8 of 22 places leave a queue; `fsck(true)` there says
   clean 8 of 8; after the next start blocks are counted too low 8 of 8 and a live file is overwritten 8 of 8. All later calls failing: 7 of 22. The same at ad223a026.
2. **New since ad223a026:** a mount now opens when its drain is refused for a damaged record ("the queue waits"). One bit in the snapshot list's inode (487 of 1,600) or
   contents (194 of 464): plain repair holds; `repair_with(accept)` gives the queue's blocks back, and the next mount frees them again: 681 of 681 counted too low, 617 with
   a live file overwritten. With the bit in the queue's own records, accept empties the queue first: no live file lost.

READ: in the kernel paths I may open, only the boot witness calls `snapshot_drop_enqueue`, and it remounts next; nobody calls `fsck(true)` or `repair_with`. So it needs a tool or a later caller.
A repair that drains, or that empties the queue in the commit in which it recounts, ends both roads.

## 2. The open findings of REPORT-3, same cases

| finding | before | now | verdict |
| --- | --- | --- | --- |
| **plain repair frees blocks in use (sweep2)** | 498, then 3 | **0** of 77,606; 0 of 1,310,760 in versions 3 to 7 (w5) | CLOSED, but Q |
| floor for a sibling written later (f01) | edit dated T+0 beside an output of T+200 | same | UNCHANGED |
| one more mount brings the old date back (f02) | T+500 goes to T+100 | same | UNCHANGED |
| touch does not use the cure (f04; READ `meta.rs:106`) | T+100 goes to T+0 | same; the line is still `fs.stamp()` | UNCHANGED |
| clock a little behind, volume without a mark (f05) | 4 of 4 missed | 4 of 4 | UNCHANGED |
| touch -d 2099 becomes the mark (f03) | with a clock nobody set | same | UNCHANGED |
| a batch: lone stamp, attribute too large, empty commit (g02, g03) | 3 lose the mark | 3 | UNCHANGED |
| name with a NUL; one bit in unused bytes (k02, k06) | closed; repair first unclean, then clean | refused at creation; never called unclean | CLOSED |
| healthy file with a hole blocks repair for good (k01) | plain repair holds | same; accepting the healthy file still opens it (41 blocks) | UNCHANGED |
| FAT: refused time write answers success | 40 stops of 690, 32 keep the old time | same; `openobj.rs` now also writes a log line | UNCHANGED |
| a08's source check | 5 of 10 changed hooks pass | 5 of 10; both files are byte for byte the same | UNCHANGED |
| one bit makes a folder read empty, create wipes it (w9) | 64 of 64, root too | 0 of 64, both | CLOSED (size 0: z) |
| snapshot index: one bit, one zeroed sector (k03, sweep2) | 1,005 blocks freed, then clean | 0; listed as damaged. 24 of 627 flips renumber a snapshot, clean | CLOSED for blocks |
| a lost piece written over (w8) | 4,092 bytes zero, clean | same | UNCHANGED |
| the root: flips that refuse a create (w1) | 409; no way out 403 | 496 (it now refuses where it lied); no way out 2 | NARROWER, see N1, N2 |
| no kernel caller of the accept road (READ) | none | none | UNCHANGED |
| repair stamps a damaged name over the good one | 13,092 of 16,148 | 13,088 of 16,148 | UNCHANGED |
| one bit in the reclaim queue, no repair (k04) | 181 of 3,584 overwrite a live file | 181 (123 flips that refused the mount now open) | UNCHANGED |
| one bit in a snapshot's inode, then a drop (w6) | 33 of 1,120 | 33 | UNCHANGED |
| also: owner reads "none" (k07); clean over a loss in a file inode (w5) | 40; 41 | 40; 41 | UNCHANGED |
| also: folder of 5 lists 1, clean (k08) | yes | refused, unclean | CLOSED |
| also: damaged record, then an ordinary change, clean and wrong (w3) | 26 of 229,609; 4 freed a block | not run at this commit | OPEN QUESTION |

## 3. x, y, z by my own cases (flips.rs), and their claims
* **(x) AGREE.** 9,632 flips in the lists of a folder of 40 and a root of 6, version 7. 2,944 accepted lists have a name that leads to another inode: 238 to one that exists
  (2.5%; theirs 1.9%), 2,706 to none. A delete through such a name was taken 239 times and lost or changed what stands under other names 229 times; 3 volumes no longer open. Overwrite and
  replace: 234 and 229. In versions 6 and 7 a rename is refused when it leads to none. The check calls none of them clean in version 7 (114 at ad223a026), but 219 in version 5.
* **(y) AGREE, 28 bits a file.** 22 of the 32 in the length word, and 6 of the 96 in the times themselves (a time of a second or more). In all seven kinds tried (plain, empty, hole,
  attributes, versions, folder, root) nothing of it reads, and a change is refused. A file can only be forgotten. The magic: 64 of 64 put right by repair.
* **(z) AGREE.** Size 0 lists empty without an error, folder and root; the check does see it. The next create leaves all old names out. In version 7 a repair then
  gives every name back (at ad223a026: lost, clean); **in version 5 they are lost and it is clean.** Every other size, and all 64 single bits, are refused; one bit makes
  0 only if the list is a power of two long.
* A list must end where its size ends: held in every case above. The parent names its child: HOLDS from version 6: 2,340 names that led to none were forgotten and every file came back (0 at ad223a026).
* A deleted damaged file's version row: NARROWER, still held for good 411 of 2,070 (925 before), all because the flipped block number names the root or a system record; beside a healthy file with a hole 1,422 of 1,422, as before.

## 4. What the cures newly broke, and what I missed before
* **N1, new.** Road 2 of Q.
* **N2, new.** Accepting a damaged root or folder while a snapshot still holds its damaged record: the folder is made anew EMPTY, the repair that would give the names back is held by the
  snapshot, and the files are out of sight until that snapshot is forgotten (488 of 494 flips in the root, 486 of 492 in a folder). Nothing is lost after that.
* **Old, missed by me.** One flip in the root's own parent word (63 of its 64 bits): check, repair and accept all answer an error ("Entry not found"), name nothing, and there is no way out. The installer reads that as unclean.
* **Old, missed by me: no repair needed.** One bit in a file's record, then an ordinary delete, then a new file: another file is lost in 55 of 4,800 (plain), 53 (large attribute), 403 of 4,534 (four versions). The check would have seen the first ones.
* The other way: `accept` on what the check names, 22,546 unclean volumes: 4,729 mended by plain repair, 12,548 by accept, 5,269 not by accept (mostly files that can only be forgotten, names that lead to none, snapshots to drop). **In none was another inode's contents lost or overwritten.**

## 5. The suite at 0e28f524b
* **dev, to its end** (44 minutes on a shared machine): 62 targets, **506 passed, 0 failed, 17 ignored**. `zz_review5_faults` needs a feature and was not built.
* **release, not at its end when this was handed back** (stopped at `replace_logic`): 43 targets so far, 331 passed, 0 failed, 2 ignored.
* The 17: **eight are known faults still in the code**, all in `time_faults.rs` (a03, a04, a11: their fault 4; b03: 5; b01, b04: 6; a09, b02: 9). Six are heavy and run in release.
  Three measure or make something (`bench_rows`, `digest_cost_4mib_replace`, `make_the_view_volume`).
