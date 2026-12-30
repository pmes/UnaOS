> This file is ONLY for questions that need Peter's answer. Nothing else. A question is erased
> when he has answered it; the answer lives where it is acted on.
> ONE file for both seats. The bench seat writes it; the cloud seat's questions are entered here
> from its notes, marked as theirs. Branch `exec-benchlog`, `docs/dev/WHITEBOARD.md`.

# WHITEBOARD — 2026-12-30 — 5 OPEN

---

## 1. USB driver file: may three changes be made to `drivers/xhci/mod.rs`? (bench)

**Asked:** may changes 1 and 3 be applied now, and change 2 once its completed form has passed review?

**Blocks:** a true "You can remove it" on USB sticks; a Linux program's "finish saving" on a
stick, which today answers "done" without asking the stick. Nothing else.

**Why you:** the file is guarded. Nobody edits it without your yes.

**The exact changes:** branch `exec-storage`, `docs/dev/evidence/storage/XHCI-ASK.md`.

| # | Today | With the change | Cost or risk |
|---|---|---|---|
| 1 | Pulling a stick while it is being read or written can stop the whole machine. | That file gets an error. The machine carries on. | Small. The check runs only after each step of a transfer. |
| 2 | "You can remove it" is said without asking the stick whether it finished saving. | The stick is asked after each save and at Eject. The sentence is said only when the stick says done. | Each save to a stick waits twice: about 5 ms in the emulator, possibly seconds on a slow stick. A stick that pauses or restarts shows a failed save. After the computer had to restart a stick holding unsaved data, the next save fails once. |
| 3 | A faulty stick that sends part and claims all can make the computer use leftover data. | A read error is reported. | A stick that works today only by luck will show errors. |

**Evidence and its limits:** type-checked and booted in the emulator in a scratch copy. A
reviewer read 1 and 3 against the code: correct. Change 2 was completed after that review and
waits for the next. None has run on a real machine.

**Options:** yes to all as asked / yes to 1 and 3 only / no.
**Recommendation:** yes as asked.
**On a no:** nothing stops. The boot warnings stay: do not pull a stick in use; Eject is not yet "safe" on USB.

---

## 2. The low-memory card: are the words right, and what does the button say? (bench)

**Blocks:** nothing. It is built with these words in one place.

**Why you:** how the system looks and speaks is yours.

**Background:** a build on UnaOS may now use almost all memory (5,024 MB of a 6 GB machine in
the emulator; the old rule stopped at 2,879 MB, too little to build the kernel). There was no
"memory is low" message for a person at all. Passed one boot. Nobody has seen the card on a screen.

| Where | Text |
|---|---|
| Card title | Memory is almost full |
| Card line | rustc is using 4,821 MB of 5,138 MB. |
| Card button | Stop it |
| Terminal, same moment | Memory is almost full: rustc is using 4,821 MB of 5,138 MB. |
| Terminal, program ended | rustc was stopped: the memory for programs is full. It held 5,024 MB. |
| Terminal, after the button | rustc was stopped from the memory card. |
| Activity view | rustc (Linux), with its MB |

**Behaviour:** the name is the largest Linux program's. The card comes when about 180 MB is left
on a 6 GB machine. The button stops everything that terminal is running, as Ctrl-C does, not only
the program named. With no button pressed and memory gone, the largest Linux program is ended; a
desktop program never is.

**Options for the button:** "Stop it" (names one program, stops the whole run) / "Stop" (never
wrong) / "Stop the build" (true only for a build).
**Recommendation:** "Stop". The rest as written.

---

## 3. The installer: is this sentence right? (bench)

> The disk did not confirm that it saved everything. Do not start from it; run the install again.

**Blocks:** nothing. Built with this sentence.

**Background:** today the installer only logs a failed "finish saving" and carries on. With the
change it stops and says this, and the disk is made bootable only after the confirmed save, so
the sentence is never said about a disk that would start.

**Options:** as written / your wording.
**Recommendation:** as written.

---

## 4. May a machine that boots from its internal SATA disk update itself? (bench)

**Blocks:** nothing. Asked before, not answered.

**Background:** UnaOS refuses to write the startup partition of an internal SATA disk, because a
wrong write there can leave the machine unable to start. So the update pane there says "UnaOS
cannot update itself on this computer yet. It does not write to the startup partition of an
internal SATA disk." The SATA driver's reset order was found wrong by review today and is being
corrected; it has not run on real SATA in its new form.

**Options:** allow now / not yet / never without a second disk.
**Recommendation:** not yet. Ask again after the MacBook Pro has booted this tree and saved to
its internal disk without fault.

---

## 5. May the cloud seat merge our closed decoder branch into its tree? (cloud)

**Blocks:** nothing on the bench. It is the first step of joining the two seats' work.

**Why you:** you put the cloud seat on self-hosting work only, and a decoder merge is not that.
They will not start without your word.

**The work:** on a new branch of theirs from their one tree (`exec-rmbp-selfcard` 671d52ace),
merge `exec-hevcjoin` 6d0a670f3: one decoder (ours), theirs removed, one image file merged three
ways, the lock files, every test suite of both sides, and the video editor's tests.

**Evidence and its limits:** our branch is closed after eight review rounds; the cloud accepted
it three times with its own files. The video editor's tests were never run on it.

**Options:** yes / no, bench does it at the join.
**Recommendation (bench):** yes. They know half of it better than we do, and it leaves our
builders on the kernel.
