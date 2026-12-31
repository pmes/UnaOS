> This file is ONLY for questions that need Peter's answer. Nothing else. A question is erased
> when he has answered it; the answer lives where it is acted on.
> ONE file for both seats. The bench seat writes it; the cloud seat's questions are entered here
> from its notes, marked as theirs. Branch `exec-benchlog`, `docs/dev/WHITEBOARD.md`.

# WHITEBOARD — 2026-12-30 — 1 OPEN

---

## 1. The installer's sentences when a save is not confirmed (bench)

**You asked:** "can it tell what failed?"

**The answer, from the storage builder reading the code at exec-storage b6205f9b8:**

- **Which disk:** yes, by model and size.
- **Which step:** the code knows (emptying the start area, the flush of everything, the last
  write, its flush) but reports only yes or no today.
- **A write error before the flush:** already has its own message.
- **Which cause:** the driver knows, but passes up only "error". Only "disk closed" can be read
  from outside today. The others need one remembered reason per disk: a small change.

**The proposed sentences. Nothing is built until you say.** `<disk>` is the model and size,
for example "Samsung SSD 860 (500 GB)".

| Cause | Sentence |
|---|---|
| The disk refused | "<disk> reported an error when asked to finish saving." |
| The disk was too slow | "<disk> did not answer in time when asked to finish saving." |
| The disk restarted itself | "<disk> restarted during the install, so some of it may be missing." |
| We had to restart it | "<disk> stopped answering during the install and had to be restarted, so some of it may be missing." |
| The disk was closed | "<disk> stopped working during the install and is switched off until the computer restarts." then "Restart, then run the install again; if it happens again, replace the disk." |
| Cause not known | "<disk> did not confirm that it saved everything." |

Every one but "closed" ends with: **"It will not start from this disk. Run the install again."**

**One honesty rule that comes with it:** "It will not start from this disk" is only true if the
installer first confirmed that the disk's start area was emptied. If that very step failed, the
ending becomes: **"Do not start from this disk. Run the install again."**

**Evidence and limits:** the causes and what the driver knows are from reading the code. In the
emulator, a refused flush left the disk bootable 3 of 3 times before the cure and 0 of 3 after,
on a disk held in memory. Nothing here has run on a real disk.

**Options:** (a) these sentences as written; (b) these with your changes to the words; (c) keep
the one fallback sentence for every cause.

**Recommendation:** (a). A person who reads "did not answer in time" tries again; a person who
reads "replace the disk" does not waste an evening.

**Blocks:** nothing. The first boot can go with the one fallback sentence.

## 2. The words the install prints as it works, and one failure screen

Asked 2026-12-30. The typed `install ssd` stood silent for minutes; it now
says what it does. These are the builder's words, in the tree on
`exec-storage-boot1`, not yet in any image. Change any of them, or say they
are good.

While it works, one line at a time:

    Reading the boot files.
    Writing the partition table.
    Copying the boot files.
    Copying the system: 1,024 of 4,096 MB
    Checking the copy.
    Checking the copy: 312 MB read
    Giving the system the whole partition, and checking it again.
    Making an empty system volume.
    Checking the new system volume.
    The install cannot be stopped halfway. It goes on.

(The numbers are examples.)

When a disk had to be restarted during the install, it stops there with:

    The disk stopped answering and had to be restarted, and lost what it
    had not saved yet. The install was stopped. Do not start from this
    disk; run the install again.

And one screen at start. If UnaOS comes up from a stick without having
opened its system volume (a race found on 2026-12-30, cured in the same
commit; this is what shows if it ever happens again), the existing screen
titled "Accounts cannot be read", with its buttons Retry, Restart and
Shut Down unchanged, now reads:

    UnaOS did not open its system volume.
    Restart the computer.

Before, in that case, it wrongly said "Two disks hold a system volume."
and "Shut Down, and start UnaOS from the internal disk."

## 3. A live count of lost pictures in the Player needs one field in bandy

Asked 2026-12-30. bandy is a guarded file, so this is yours.

When a film has damaged pictures, the decoder now holds the last good
picture and the film goes on. The editor already shows "n pictures lost".
The Player cannot: its line about the film is sent once, when the film
opens, so a count that rises during play never reaches the screen.

What would change, and nothing else:

1. bandy: one new field, `lost_pictures: u64`, on a message sent during
   play.
2. `media_bus.rs` fills it from `Player::info()`.
3. The Player's face reads it and shows "n pictures lost".

Say yes and it is built on the decoder's branch as its own commit, for you
to read before it merges. Say no and the Player stays as it is: the film
plays, and only the editor and the export report say how many were lost.

## 4. How far a time server is believed (bench)

Found while curing file dates. A time server's answer is not signed, so a
wrong or forged one looks like a right one. Read in the code, not run.

**Today:** the answer is believed at once, whatever it says. A file saved
under a wrong date keeps it. If the date was ahead, that file afterwards
looks newer than every later edit, and a build tool skips work it should do.

**Proposed** (from the cloud's cold reader, taken up by the builder):
1. An answer less than a day from the running clock is taken, nobody is
   asked. So is the first answer on a machine whose clock is not running
   (no battery), unless it lies before the newest date on its disks.
2. Any other answer changes the clock on the screen only. File dates go on
   in order from the last one, and no disk is set back for it.
3. A person who sets or confirms the time makes it count for files too.

**What a person would see,** only in case 2, once:
"The time server says 3 March 2031. This computer said 30 December 2026.
Is 3 March 2031 right?" with buttons "Yes" and "Set the time myself".

**Cost:** a computer that was off for days with a clock that ran wrong asks
once. One that nobody looks at goes on with old dates until someone does.

**The question:** may a person be asked at all (the dialog above), or should
case 2 only be written to the log? And are the words right?

Details: `exec-finetimes:docs/dev/evidence/finetimes/OWED.md`.

## 5. May the seat download the H.264 and HEVC standards' texts (bench)

The decoder builder cured five faults in H.264 from memory of the standard
and from the test films, because the standard's text is not on this
machine. Its reviewer worked from memory too, and the two disagreed once.

**The ask:** download ITU-T H.264 and ITU-T H.265 (the published
recommendations, free PDFs from the ITU's own site, itu.int) into the
fetched-files folder, for builders and reviewers to read. Nothing is
installed and nothing runs. A new download is never the seat's decision,
so it is asked here.
