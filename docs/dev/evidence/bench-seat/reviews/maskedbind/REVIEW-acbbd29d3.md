# REVIEW: exec-maskedbind at acbbd29d3 (code f14d32833), last short confirm

REVIEW: PASS WITH CONDITIONS

Read by sha: `git diff b05151188..acbbd29d3 -- unaos`, the callers of the FAT move, the compositor gate, and the builder's
runs.txt and Pi serial logs. No build and no run by me. Paths are under `unaos/crates/kernel/src`.

## 1. The move (fe9c896d3), `fs/fat.rs` `move_entry`

The three-way answer after a failed removal is built as asked (:3861-3877). Every branch:

| Where | State on the disk | What the person is told |
|---|---|---|
| marking fails, :3844 | old name; perhaps an empty new one | an error; harmless |
| contents write fails, new entry removed, :3851 | old name only | an error; right |
| **contents write reports an error but landed, AND the removal at :3852 fails** | **two names, one chain** | **a plain disk error, no warning** |
| old still live, new one removed, :3868 | old name only | an error; right |
| old still live, new one not removed, :3869 | two names | the new sentence |
| old gone, :3870 | new name only | moved; right |
| old unreadable, :3871 | two names, or the new one only | the new sentence ("may") |
| old gone, then the read-back at :3881 fails | new name only | a plain disk error; the owner row stays at the old place, so an owned file is closed to ordinary accounts |

No branch leaves the chain with no name, given a disk that reads back what it holds. A write that is reported failed and
lands after the read-back would defeat it; nothing in this code can see that.

**CONDITION 1.** At :3852, if the removal fails, return `HalfMoved`. One line.

The sentence itself reaches the shell's `mv`, the Trash and the file browser. Two roads spoil it:

**CONDITION 2.** `fs/trash.rs:285`. `rm x` goes through the Trash. On a half-move the line would read "x: not deleted (The
disk failed ... deleting either one damages the other ...); `rm -P x` deletes it now". It offers the very command that does
the damage. Leave the `rm -P` tail off for this error.

**CONDITION 3.** `video/quarry/undo.rs:287`. Undo or redo of a move turns every error into "rename-failed", so the sentence
is lost. Pass it through, or at least give this error its own words.

For the queue, not conditions:
- `trash_core` (`unaos/libs/fs/trash_core/src/lib.rs`:339) ignores the result when it moves a file back after the index
  failed. A half-move there is silent.
- After a half-move into the Trash, "empty" would free the file's clusters. The person has been warned, nothing stops it.
- No fixture fails these writes. The ledger should say this code has never run.

## 2. The 48 ms pickup: DECISION: LAND IT AS IT IS

`video/wm.rs:34177`, called only by the `glass` task (`video/fbcon.rs:4016`).

**Correct by reading.** A fold leaves its damage on the table before it sets the flag (:27648). The pickup takes the flag
first and looks for damage second, so a fold that comes in between is either seen or leaves the flag set again. Nothing is
lost.

**It cannot storm.**
- It needs a flag, and only a new fold sets one. Taking it clears it.
- Its own pass counts as an entry (:27665), which starts the 48 ms again. If its pass folds, another core entered, which
  does the same. So it runs at most about 20 times a second, and only while folds keep coming with damage left behind.
- The first two forms had no such rest, which fits the 814 to 1181 folds.

**It cannot get past the gate.** It calls `composite()`, so the dying-panel refusal and the compositor gate both apply. If
a pass starts between its look and its call, it waits or folds like any other caller. The declined-pass arm beside it has
always done the same.

**The red `wc-i reopen` is not evidence against it.** The builder reports `glass=0` in every boot of this form, so the
pickup drew nothing in that boot. The fixture (:22046-22049, :22062-22064) reads the panel at once after presenting, the
same weakness as the old retile fixture. `wc-j vacate` was red in both halves of that round. Three rounds are too few to
tell the two apart by numbers; the decision rests on the reading and on the zero count.

**Why not drop it.** Without it a fold after the holder's last look has no timed taker on the Pi, and a still desktop keeps
a stale window until something draws. The cost of keeping it is a few loads each 16 ms.

Limits to write down:
- It has never been seen to act. Say so in the ledger, and keep `glass=` in the rollup.
- It looks only at window damage and owed erases (`comp_gate_owed`, :27591). A fold that carried only a bar, menu or
  pointer repaint is still not taken.

The retile fixture fails above 100 ms again (:23387). The queue row FOLDFIXTURES covers the other fixtures that look at
once; it is the right next step.

## Fit to close?

Yes, once conditions 1 to 3 are in. Each is a line or two and none touches the good path, so a type-check is enough. I do
not need to see it again.
