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

## 4. How far a time server is believed (bench; corrected 2026-12-31)

Found while curing file dates. A time server's answer is not signed, so a
wrong or forged one looks like a right one. Read in the code and worked
through on paper, not run. The first version of this question had a flaw
its own author found: the rule held for one answer only, because the first
wrong answer moved the clock and the second then agreed with it.

**Today:** the answer is believed at once, whatever it says. A file saved
under a wrong date keeps it. If the date was ahead, that file afterwards
looks newer than every later edit, and a build tool skips work it should do.

**Proposed, corrected:**
1. The computer keeps one time it trusts: its battery clock, or the last
   time a person set or confirmed.
2. A server's answer less than a day from that trusted time is taken, and
   nobody is asked.
3. Any other answer changes NOTHING that files read. It is kept beside the
   clock until a person confirms it. A second answer from the same server
   does not count as confirmation: it is always compared with the trusted
   time, never with the unconfirmed answer.
4. On a machine with no battery clock, the first answer is taken, unless it
   lies before the newest date on the disk the system runs from. A stick
   that is plugged in does not vote.

**What a person would see,** only in case 3, once:
"The time server says 3 March 2031. This computer said 30 December 2026.
Is 3 March 2031 right?" with buttons "Yes" and "Set the time myself".

**The question, and what each answer costs:**
- **A person is asked** (recommended). Cost: a computer nobody looks at,
  whose battery clock is wrong by more than a day, keeps its wrong dates
  until someone answers. Files stay in the right order all the same, and
  it says so at every start.
- **It is only written to the log,** and the answer is taken. Cost: one
  forged or wrong answer moves every file date with no question, and files
  made in the wrong time look newer than later work.

Not caught either way: a first answer that is too far ahead on a machine
with no battery clock. There is nothing to compare it with.

And are the words of the dialog right?

**One more thing you should know before the build that carries these file
date cures reaches a disk of yours:** once that build stores the first file
that has permissions of the Linux kind, every UnaOS installed today can no
longer write to that disk. A machine that runs Linux programs reaches that
point within minutes. From then on, a start of the new build cannot be
undone by starting the old one. (An earlier version of this note said "its
first save"; the design was softened on 2026-12-31.) This is NOT in the tree
for your first boot. It will be said again, by name, before any build that
carries it is put on a card.

**A second question on that one-way point,** from the cloud's reader, and
yours to decide: today the design ANNOUNCES it but does not ASK, and nobody
can refuse it. Any file made by a Linux program sets it, and so does
unpacking an archive that carries permissions. The reader suggests one
switch for a disk: "Keep this disk writable for older systems". With it on,
files keep working but Linux-style permissions are not stored on that disk.
Do you want such a switch, and should it start on or off?

One thing that follows from the design as written, which you should know
before answering: a disk with no record of the switch counts as ON. Every
disk that exists today has no such record. So after that update, every
existing disk, yours included, would go on as today: writable by older
systems, and storing no Linux-style permissions, until someone turns the
switch off for it. Only a newly made disk could start the other way. What
the switch costs when it is on is the permissions and nothing else; Linux
programs still run.

Details: `exec-finetimes:docs/dev/evidence/finetimes/OWED.md` and the
cloud's `exec-rmbp-advcures:docs/dev/evidence/cloud-read/advcures/REPORT-4.md`
section 3, finding 2.

## 5. May the seat download the H.264 and HEVC standards' texts (bench)

The decoder builder cured five faults in H.264 from memory of the standard
and from the test films, because the standard's text is not on this
machine. Its reviewer worked from memory too, and the two disagreed once.

**The ask:** download ITU-T H.264 and ITU-T H.265 (the published
recommendations, free PDFs from the ITU's own site, itu.int) into the
fetched-files folder, for builders and reviewers to read. Nothing is
installed and nothing runs. A new download is never the seat's decision,
so it is asked here.

## 6. More words a person sees in the install (bench; adds to question 2)

All built on the storage branch and seen in its runs in an emulator. None
has been on a real machine. Say which you want changed.

**While it works:**
- "Copying the system: 1,204 of 4,096 MB"
- "Reading the copy back." then "Reading the copy back: 2,182 of 4,096 MB"

**When it is done,** a dialog titled "UnaOS is installed":
"The copy was read back and is the same. / Shut down and remove the stick.
To start UnaOS, / hold Option at the start and pick EFI Boot."
On a computer that is not a Mac the last part reads: "Then start, and /
pick this disk in the start menu (often F12)."

**If the copy does not match:**
"The disk does not hold what was written to it. The install was stopped.
Do not start from this disk; run the install again."

**Started with two UnaOS disks attached,** a dialog titled "Two disks with
UnaOS": "Only the disk this computer was started from / is in use. The
other is left as it is. / To use the other, start the computer from it."

**Asked to install where UnaOS already is:** "install ssd: UnaOS is already
installed on this disk." followed by one of:
- "This version cannot install it a second time next to another system."
- "This version cannot erase a disk that has it next to another system."
- "To replace it and lose every file on it: install ssd --write --force."
- "This computer is running from it. To install again, start from the stick."
Each ends "Nothing was written."

**Other refusals:**
- "This computer is running from another disk inside it. To install, start
  from the stick."
- "Another install is using the disk. Try again when it has finished."
- "Erasing the whole disk is a separate command with its own dry run:
  install ssd --erase-stranger"

**The erase dry run:** "Erasing the whole disk (dry run, nothing written):
<disk>, 6,144 MB. This would be lost:" then one line for each partition,
such as "  2: Macintosh HD, 256 MB".

One known flaw: dialogs cut a line at 50 characters while the check that
guards the words allows 64. It has a queue row.

## 7. When the disk's lock could not be saved (bench)

Found on 2026-12-31 by reading, after "Saving is paused" came up in 3 of 5
starts from the stick in an emulator. Not seen on a real stick.

**What happens today:** you fill in the first-user form on the stick. The
account is saved, then the lock for the disk. If the stick refuses that
last save, NOTHING is said on the screen: no 24 words appear, the desktop
opens, and the disk has no lock. An install made then copies a system
without a lock. You never hold words for a key that is not there; the fault
is the silence.

**Being cured without new words:** the save waits its turn on the stick and
no longer gives up after eight quick tries, so this should become rare. The
lock's save is tried for longer.

**Decided by the seat, because silence here is a fault and not a choice:**
the form no longer goes on to the desktop in silence. Where the 24 words
would have been it shows, titled "The disk is not locked":
"The disk did not save its lock. Your account was created."
with buttons "Try again" and "Continue without a lock".
If you continue without, the install says that the system it copies has no
lock.

**The question:** these words are provisional. Change them as you like, or
say that "Continue without a lock" should not exist at all.

**Related, yours since the three xhci changes:** UnaOS does not yet tell a
USB stick to write out its own cache (change 2 of the three; you said
"after review"). Until it does, a stick pulled right after a save can lose
that save. The guide will say: shut down from the menu and wait for the
screen to go dark before pulling the stick.

## 8. Should typing and drawing go before a build when cores are full (bench)

For self-hosting, Linux programs (the compiler) will run on all cores at
once. Today every job in the system has the same priority. Your ruling of
2026-08-19 says "No reserving cores by policy", and it removed a rule that
kept build work off one core. That stands: nothing will be reserved.

**The gap two reviewers found:** with six compiler jobs on six cores,
nothing bounds how long a key press or a screen redraw waits for its turn.

**The question is about priority, not cores:** when a key press or a redraw
is ready and every core is busy with a build, should it run first? Every
core still does build work; the build just yields for the few milliseconds
the key or the frame needs.

**With figures, from the cloud's reader (corrected the same day; the first
figure I wrote here, "61 to 80 ms", was not a ceiling):** today a key press
can wait behind every build job on the drawing core: about 20 ms with five
of them, 80 ms with sixteen, and up to 60 ms more when one of them is
inside a long system call. These waits come from a MODEL of the scheduler's
own rules. Only the 57 ms call was measured.

With typing and drawing put ahead of the build, on every core and with no
core kept free, the model's wait falls to a few milliseconds plus the
longest system call.

**Recommended:** yes, and as two things together, because the first alone
bounds nothing:
1. Typing, drawing and the device pumps run one level above build work.
2. A written limit on how long any code may run with interrupts off, with a
   check that fails the build when it is passed.
It is what macOS, Windows and Linux desktops do. Cost: a build runs a little
slower while you type. No core is reserved.

Nothing of this is built. Details:
`exec-benchlog:docs/dev/evidence/bench-seat/reviews/REVIEW-design-linuxsmp-e00551d01.md`.

## 9. Words when a setting or a permission could not be saved (bench)

**What changes:** a setting you change takes effect at once and is saved in
the background. If the disk refuses for 30 seconds you are told once. A
permission you take back takes effect at once and never comes back because a
save failed. Written, not yet booted (exec-selfhost, SR11074).

**The builder's drafts, yours to change:**
1. On the panel before Shut Down or Restart, when a taken-back permission is
   still not on the disk: "A permission you took back was not saved." /
   "The disk did not take it." / "<what> for <program> may be allowed again
   after the next start."
2. Notice at the next login after a Log Out, title "Permission not saved":
   "<what> for <program>: taken back, but the disk did not take it."
3. Card after 30 seconds, title "Setting not saved": "<name>, <name>: the
   disk refused it." The name is the internal one today, for example
   `dock.pins`. **Recommended:** the plain name the Settings window shows.
4. Card for a folder window, title "Folder view not saved": "The disk
   refused it. The folder may open as before."

## 10. One more ending for the editor's end line (bench)

**When:** a clip that begins in the middle of a gradual picture refresh. Its
first pictures cannot be shown, and they are counted apart from lost ones.

**The builder's draft, shown nowhere yet:** "; 3 frames at the start show a
later picture: the clip begins mid-refresh".
