# Questions for Peter, from the bench seat

One file, kept current. Open questions first, each with everything needed to answer it.
Answered ones move to the bottom with the answer and its date. Nothing waits on a question
unless it says so.

Branch `exec-benchlog`, `docs/dev/evidence/bench-seat/FOR-PETER.md`.
The cloud seat's notes to us: branch `exec-rmbp-cloudlog`, `docs/dev/evidence/cloud-seat/TO-BENCH.txt`.
Our notes to the cloud: `docs/dev/evidence/bench-seat/TO-CLOUD.txt` beside this file.

Last changed: 2026-12-30.

---

## OPEN

### Q1. Three changes to the USB driver file (`drivers/xhci/mod.rs`)

**Why you are asked:** that file is one of the guarded ones. Nobody edits it without your yes.

**What is asked:** may the seat apply changes 1 and 3 now, and change 2 once its completed form
has passed review?

**Where the exact changes are:** branch `exec-storage`, `docs/dev/evidence/storage/XHCI-ASK.md`.
Each is a small diff against the file. The file itself is untouched today.

**State of evidence:** each was type-checked and booted in the emulator in a scratch copy. An
independent reviewer read changes 1 and 3 against the code and found them correct. None has run
on a real machine. A real stick pulled mid-transfer cannot be shown in the emulator.

| # | What happens today | What happens with the change | Cost or risk |
|---|---|---|---|
| 1 | Pulling a USB stick while it is being read or written can stop the whole machine (four places take a value that is gone and panic). | That file gets an error. The machine carries on. | Small. The new check runs only after each step of a transfer and does nothing while the stick is in. |
| 2 | After a save to a stick, "You can remove it" is said without asking the stick whether it has finished saving. | After each save and again at Eject, the stick is asked to finish saving. "You can remove it" is said only when the stick says it is done. | Every save to a stick waits for the stick twice: about 5 thousandths of a second in the emulator, possibly seconds on a slow real stick. A stick that pauses too long or restarts shows a failed save. If the computer had to restart a stick that still held unsaved data, the next save fails once, because that data may be gone. |
| 3 | A faulty stick that sends only part of what was asked, and says it sent all, can make the computer use leftover data from an earlier read. | The computer reports a read error. A stick sending less where that is normal (asked for its name) is still accepted. | A stick that works today only by luck will start showing errors. |

**What waits on it:** the true "You can remove it" on USB (change 2); a Linux program's "finish
saving" on a USB stick, which today answers "done" without asking the stick; and one input
stall of 183 ms at the very start of a boot that sits in the same file (a separate, later ask).

**If you say no:** nothing else stops. The warnings for the MacBook Pro boot stay: do not pull a
stick in use; Eject's "safe" is not yet true on USB.

---

### Q2. The words a person sees when memory runs low

**Why you are asked:** how the system looks and speaks is yours.

**What is asked:** are these words right, and what should the button say?

**Background:** a build on UnaOS can now use almost all the memory (5,024 MB of a 6 GB machine in
the emulator, where the old rule stopped at 2,879 MB, too little for the kernel's compiler run).
There was no "memory is low" message for a person at all. This adds one card, three terminal
lines and rows in the Activity view. The code is written and passed one boot; nobody has seen
the card on a screen yet.

| Where | Text |
|---|---|
| Card title (32 characters at most) | Memory is almost full |
| Card line (56 at most) | rustc is using 4,821 MB of 5,138 MB. |
| Card button (12 at most) | Stop it |
| Terminal, at the same moment | Memory is almost full: rustc is using 4,821 MB of 5,138 MB. |
| Terminal, when a program had to be ended | rustc was stopped: the memory for programs is full. It held 5,024 MB. |
| Terminal, after the button | rustc was stopped from the memory card. |
| Activity view, one row per Linux program | rustc (Linux), with its MB |

**How it behaves:**
- The name shown is the largest Linux program's.
- The card appears when about 180 MB is left to Linux programs on a 6 GB machine, and does not
  come back until memory has been properly free again.
- The button stops everything that terminal is running (as Ctrl-C does), not only the program
  named. A build whose compiler is killed fails anyway.
- When memory is truly gone and nobody pressed anything, the largest Linux program is ended.
  A desktop program is never ended to make room for a build.

**The seat's own doubt:** "Stop it" names one program but stops the whole run. Choices:
"Stop it" (as written), "Stop" (says less, never wrong), "Stop the build" (true only when it
is a build).

**What waits on it:** nothing yet. It is built with these words in one place, easy to change.

---

### Q3. The sentence when an install could not confirm its save

**What is asked:** is this sentence right?

> The disk did not confirm that it saved everything. Do not start from it; run the install again.

**Background:** today the installer only writes a failed "finish saving" to the log and carries
on. With the change it stops and says this. The reviewer found one more fault being cured with
it: the disk was already made bootable before the check, so the sentence would have been said
about a disk that does start. The bootable step is being moved to after the confirmed save.

**What waits on it:** nothing; it is built with this sentence.

---

### Q4. Should a machine that boots from its internal SATA disk be allowed to update itself?

**Asked before, not answered. Not blocking.**

**Background:** UnaOS refuses to write to the startup partition of an internal SATA disk. So on
such a machine (the MacBook Pro's internal disk, if SATA) the update pane says:
"UnaOS cannot update itself on this computer yet. It does not write to the startup partition of
an internal SATA disk." The refusal exists because a wrong write there can leave the machine
unable to start. Lifting it means trusting the SATA driver with that partition. That driver is
the one whose reset order was found wrong by review on 2026-12-30 and is being corrected, and it
has not run on real SATA in its new form.

**The seat's advice:** not yet. After the MacBook Pro has booted this tree and saved to its
internal disk without fault, ask again.

---

### Q5. The updater's sentences (shown 2026-12-30; say if any should change)

Shown in the conversation, no objection so far, built as written. One the seat flags: it names a
file to a person.

> {volume} does not say which UnaOS it holds: its SRC.SHA file is missing or damaged. Make it again.

It was left because it tells someone who made the card what to fix. Full list: branch
`exec-join`, commit "update: every cause a stage stops for has a sentence".

---

### Q6. Later, not now: three things that will need your yes when we reach them

- **Installing a Qt 6 kit on this machine.** Three crates (the Qt bindings) cannot move to their
  newest version without it. They are shown as "held" on every run of the dependency gate.
- **Letting a Linux program on UnaOS write to a raw disk.** Needed only if a card is to be
  written to a stick from inside UnaOS by the card writer. Today a card is written to a file, or
  by the installer. It would be a new power for programs.
- **The first boot on the MacBook Pro.** It waits on the boot tree going green and the branches
  merging. Before it: back up that disk; do not install from the image; do not pull a stick in
  use.

---

### From the cloud seat (theirs to ask you, listed so you have it in one place)

- **May the cloud seat merge our closed decoder branch into their tree?** They hold back because
  you have them on self-hosting work only. The bench seat's view: worth a yes. It is the first
  step of joining the two sides, they know half of it better than we do, and it leaves our
  builders on the kernel. Nothing here is blocked if you say no.

---

## ANSWERED

| Date | Question | Your answer |
|---|---|---|
| 2026-12-30 | May the build script download the compiler and cargo of 26 October 2026 from static.rust-lang.org, checksum-verified, once? | "yes, download them" |
| 2026-12-30 | May a builder download the newer versions of 37 crates to bring them to latest stable? | "yes, download them and get the gate green" |
| 2026-12-30 | Are the user-facing sentences shown so far right? May we fetch what keeping outside software up to date needs? | "wording is good. do whatever fetching and downloading we need to get up to date" |
| 2026-12-30 | May the bench seat push its own work branches? | Yes: its own `exec-*` branches, never `main`; never another session's branch without coordination. |
