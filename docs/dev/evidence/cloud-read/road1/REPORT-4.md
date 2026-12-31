With two askers on two cores, by reading: **USB stick (xhci): CAN REFUSE WRONGLY. AHCI: SAFE BUT MAY WAIT. NVMe: SAFE BUT MAY WAIT. SD card (sdhc): SAFE BUT MAY WAIT. EHCI: NOT A DISK ROAD. The mount lock and its commit ticket: CAN REFUSE WRONGLY (and may wait masked without a bound). I found no road that CAN CORRUPT.**

Tree 09d974936, by reading only; nothing was run. Paths are under `unaos/crates/kernel/src/`. **None of the four decided cures is in this tree:** no kernel file on these roads changed since 79abb1720. The PC (x86) build is meant throughout; the Pi's `emmc2` was not read.

**(a) One core, one interrupting the other.** AHCI, NVMe, SD: cannot happen. The holder keeps its core for the whole command (`drivers/block.rs:4039`, `drivers/sdhc.rs:3620`) and no interrupt handler asks a disk. USB: a holder that gave up its mark, or an unmarked one, can be switched out; a masked second asker is then refused at once, an unmasked one waits. **(b) Two cores:** the table.

| Road | What serialises it | What the second asker gets | Longest masked, by the constants | Completion | A timeout, and the other's command |
|---|---|---|---|---|---|
| **USB stick** | one loan of the whole controller, for all sticks on it; one pending-command record (`drivers/xhci/mod.rs:3398`) | unmasked: waits up to 6 s. Masked: spins at most 10 ms, or Busy at once (`block.rs:4330,4398`) | asking: 10 ms a claim. Holding: 6 s for one stage (`xhci/mod.rs:1184`), more with recovery (not summed) | the holder polls the event ring; tick or interrupt only wakes it | recovery runs inside the holder's loan and addresses its own disk; nobody else's command is out. The others are refused meanwhile |
| **EHCI** | - | bulk pipes serve Bluetooth only (`drivers/ehci/mod.rs:778`) | - | - | - |
| **AHCI** | one loan per disk, one command slot (`drivers/ahci.rs:692`, `drivers/diskcmd.rs:523`) | spins up to 1.5 s, then Busy, nothing sent (`ahci.rs:1443`); the task that draws: Busy at once | asking: 1.5 s, plus 1.5 s if part has landed (`block.rs:6066`). Holding: 15 s a call, about 20 s a save beyond normal time (`diskcmd.rs:60,127`) | polled by the holder; no interrupt | link reset of that port only (`ahci.rs:612`); one command is out at a time, so no other can be hit |
| **NVMe** | one loan of the controller, one command at a time (`nvme.rs:601`) | as AHCI (`nvme.rs:613`) | as AHCI | polled; the interrupt only ends a sleep, for an unmasked holder on one core | Abort, then controller reset, inside the loan (`nvme.rs:466-497`); a late answer is recognised by its number and dropped (:299) |
| **SD card** | one loan of the card | spins up to 1.5 s, then Busy (`sdhc.rs:4267`) | asking: 1.5 s. Holding: 32 s for ONE lost wait of a 64-block write; 66 such waits are allowed in one write (`sdhc.rs:3576,3704,3740,3770`) | polled | stop command and line reset inside the loan (:1675) |
| **Mount lock + ticket** (PC desktop build) | `MOUNT`, and during a save the ticket | masked: ticket held = Busy AT ONCE (`fs/unafs.rs:4566,4594`); lock held = masked spin (`video/renderwedge.rs:229-234`). Unmasked: ticket 1.5 s, then Busy; lock: gives its core away, no limit | asking: **no limit on USB and SD**; on AHCI and NVMe only while one command is out over 100 ms, after 1.5 s. Holding: the disk's own figures above | - | an error can close the mount for everybody (report 3) |

**What the callers above do with Busy** (report 3's table still holds; new here is the Linux side, which does wait):

| Caller | On Busy |
|---|---|
| Linux call (read, write, open) | asks again every 1 ms, 30 s in all for one call, then EAGAIN (`fs/diskwait.rs:19`) |
| Linux page fault | the same with its own 30 s; then **the program is ended** (SIGBUS, `arch/x86_64/linuxabi/vm.rs:768`) |
| UnaOS program's read | one ask, then "try again" to the program (`fs/vfs.rs:4913`) |
| Kernel task, unmasked | 1.5 s for the ticket, then whatever that task does with Busy (the key: gives up in silence, report 3 F3) |
| Root write of a save, disk still busy after its wait | doubt, look-back, pause (report 3 F2): also possible on AHCI and NVMe, but only after 1.5 s |

## Findings, HIGH first
**F1 HIGH, READ. The mount lock's masked spin exists, and by the code it has no end of its own.** It is `Turn::wait`, `video/renderwedge.rs:219-236`, called at `fs/unafs.rs:1062`. Every system call enters masked (`arch/x86_64/syscall.rs:287`), so it takes the spinning arm. The only way out besides a free lock is `stuck()`, and that knows AHCI and NVMe alone (`diskcmd.rs:287,296`), and only while ONE command has been out for over 100 ms. A holder that makes many short commands never trips it. The loop also starts over without counting when another core wins the race (`unafs.rs:1075`), past both the 8 tries and the 2 s budget (:1079). It waits for whatever the holder does under the lock: disk reads, or a whole save.
What limits it today: a masked asker first looks at the ticket and is refused at once if another task is saving (F2). So it spins only behind a holder WITHOUT a ticket (a reader, or the direct `with_unafs` users such as the name index), or when the saver took the ticket just after the look. The builder's statement is therefore CONFIRMED, but "every save is spun through" would be too much.

**F2 HIGH, READ. The ticket refuses at once, for a reason that is only true on one core.** The comment says the holder may be on THIS core and cannot run (`unafs.rs:4564`). On two cores it is running next door and would be done in a moment. All readers are refused as well, for the whole operation: the ticket is kept across every part of a long write (:4713-4719). Linux calls survive this by asking again each ms. Others do not. The unmasked bound is 1.5 s (:4554), while the tree itself says that a legal commit was seen to take 10 s (`diskwait.rs:17-18`).

**F3 HIGH for several cores, READ. There is no queue anywhere, so the wait does not grow in turn, it is drawn by lot.** The loans, the lock and the ticket all go to whoever asks at the right instant. With N programs that commit all the time, each commit taking c, the average wait is about (N-1) x c, and nothing limits an unlucky one except the 30 s; then a call answers EAGAIN, and a page fault ends the program. A sleeping asker (1 ms steps) also loses to one that is awake and comes back at once. Reads without the lock are checked against the root's number and tried 3 times (:5987); with others committing constantly they fall back to reading under the lock, which feeds F1. Two tables are also finite: 16 sleeping places (the 17th still sleeps by another way, `diskwait.rs:61`) and 64 save clocks (`diskcmd.rs`, `OPS`).

**F4 MED, READ. Waiting behind others is charged to the save, and then reported as a disk error.** Each wait for the disk beyond 100 ms is taken from the save's 20 s (`diskcmd.rs:248-249`). With less than 5 s left the next command is not sent, and the answer is `Io`, not `Busy` (`ahci.rs:1439`, `nvme.rs:609`). The file system then treats a command that was never sent as a failed one, and the mount can be paused on a healthy disk. It needs 15 s of such waits in one save: rare, but this is the decided rule "never sent is not in doubt" broken a second time, on the owner's own road. Whoever builds that cure should include it.

**F5 MED, READ. The 1.5 s for the disk is shorter than what the driver allows its holder** (15 s a call; a flush up to 12 s). A flush on a full cache, or one reset, makes the other core's command Busy on a healthy or recovering disk. That is a true answer (nothing sent), but if it falls on a root write it becomes report 3's doubt.

**F6 MED, READ. The SD card's worst hold is far beyond the rest.** One 64-block write may wait 32 s at each of 66 points; the card is not covered by `stuck()`, by the save's 20 s, or by the count of losses. A bad card can hold one core masked, and through F1 a second one, for half a minute at the first lost wait.

**F7 MED, READ, not yet anybody's case. On an ENCIPHERED volume the short holds are gone.** There the save is not split: the whole commit runs under the lock, masked (`unafs.rs:4743-4744`), and reading outside the lock is off (:3579), so F1 gets its longest holds. The owner's disk is NOT such a volume: the first account's key slot is made with cipher 0, the blocks stay plain (`keyring.rs:1081`, `libs/fs/unafs/src/keyslot.rs:346`; the design says so at :47-50). In the kernel only a test makes an enciphered volume (`tests.rs:1155`). If encryption is ever switched on, F1 has to be cured first.

**F8 LOW, READ. Two places take the lock by a plain masked `lock()`:** `force_remount` (`unafs.rs:1257-1258`) and the release after a stack overflow (:3322-3323). Both mask BEFORE they wait, so even an unmasked caller spins masked.

## The questions one by one
- **Can a command, buffer or slot be corrupted by two askers? No, READ.** Each road has one command out at a time, and buffer and queue indexes are touched only under the loan. If a command was left behind, the next asker settles it BEFORE touching the buffer (`ahci.rs` `settle`, `nvme.rs` `settle`). If the holder's task dies, the record comes back marked and the device is reset first.
- **Does one asker's error path fail or repeat the other's write? No, READ.** Only the holder's own command is tried again, inside the same hold. The one effect on others is honest: a reset may lose writes in the drive's cache. It is counted, and everybody's next flush check sees it (`block.rs:6180`, `unafs.rs:404`). It can refuse a save whose own blocks were fine, never the reverse.
- **Is Ok ever given for the other's write? No, READ.** AHCI has one slot; NVMe compares the number. A flush by A covers B's finished writes too, which is what a flush means.
- **A masked wait bounded by a count, not a time:** the 8 restarts, still (`unafs.rs:915`): microseconds when masked. And F1, bounded by neither.
- **Flush:** AHCI `FLUSH CACHE EXT` and NVMe `Flush`, sent by the volume's commit through one call (`block.rs:6196`), never sent twice. SD: none; each write waits until the card has finished. **Stick: none.**
- **NVMe with 4 KiB sectors, PARTLY READ:** a 512-byte write is read-change-write in two holds (`block.rs:4217`). It is safe only because the mount lock is held around it; a future second writer outside that lock would lose data.

## The owner's machine
You write "2012 laptop"; an earlier message said 2015. The roads are the same if both have a SATA disk.
- **At install: USB and AHCI.** On the stick there are two askers: the installer's long reads (patient, up to 6 s each) and the system's own saves (masked, 10 ms). The saves lose: this is this morning's pause. On the internal disk the installer is, as far as I read, the only writer. Neither road can corrupt the copy.
- **Afterwards: AHCI alone.** An occasional overlap costs waiting, up to 1.5 s, not a refusal, so this morning's pause should not follow him there. What remains is F4 and F5, in a drive's bad moments. His keyed disk still has the split save, with short holds (F7).
- **Before Linux programs run on several cores,** F1 to F3 come first: a time limit in the spin, sleeping instead of spinning, a queue. The disk drivers themselves are ready for two askers.

## Not reached
The Linux process lock when its holder sleeps for the disk: `diskwait.rs:23` asks only that no task "of its core" spins for it, a sentence written for one core; **whoever builds the several-cores design must check it.** Also: the sum of the stick's full recovery ladder and what a port power cycle does to other devices on a hub; the direct `with_unafs` uses one by one (about 90 under `fs/`, many of them tests); the FAT side's own locks; the Pi's and the Orin's drivers; `irqstorage.rs` beyond its head; who holds the stick at each restart in `STICK-BUSY.txt` (the file does not say, and neither can the code).


## Added: the pause has refused the first user's account
Read at 09d974936; at the stage branch's tip 7f9d25399 the kernel differs only in `serial_ring.rs`. `STICK-BUSY.txt` at that tip holds five boots, 3 paused, and in the one where the form was open the account was then written. **The refused-account boot (4 of 6) is not in it;** I have it only from the message.

**(i) What is on the disk, and what the second Enter does. The second Enter makes the account cleanly, READ.** The row is saved first; only if that succeeds are the home and the password written (`fs/users.rs:2492-2493`, `:3288-3297`). "Could not create the user" (`:3291`) therefore means:
- **No home, and no account that counts.** The table in RAM is put back (`:848`), so "exists" cannot fire, there is no second account, and even the number (uid) is the same.
- **`USERS.DAT` is never half replaced.** The save is a chain of separate transactions (`fs/sysleaf.rs:121-161`): make `USERS.NEW`, mark its owner, write it, read it back, drop the old `USERS.DAT`, rename. The log line `[users] save ... FAILED reason=` names the step:

| `reason=` | left on the disk | at the next START, if nobody presses Enter again |
|---|---|---|
| `mkdir-system`, `create` | nothing new | form again |
| `owner-stamp` | an empty `USERS.NEW` without owner, if its removal was refused too | ignored, form again |
| **`write`** | **an empty `USERS.NEW` that belongs to the kernel** | **"damaged": see below** |
| `readback`, `stat`, `unlink`, `rename` | a whole `USERS.NEW` | taken, but its row is marked unfinished: not counted, removed, form again (`users.rs:524,5843`) |

- **The leftover does not trip the next attempt:** it is removed first (`sysleaf.rs:128-130`). One exception: if that look itself is refused as busy, it is read as "not there", the create then meets the old name and fails. A third Enter works.
- **Found on the way, HIGH, PARTLY READ (I did not follow the screen to the glass).** After `reason=write`, or a power cut between those two steps, on a machine with no `USERS.DAT` yet, the next start reads the empty `USERS.NEW`, calls it damaged (`users.rs:5571`, `:5389-5393`), and the accounts question ends at "Start from the UnaOS stick to reinstall" (`libs/fs/wholefile_core/src/seat.rs:884,1103`) instead of the form. Nothing was lost; there was never an account. It should be read as "no accounts".
- **My third report's sentence, made exact:** a failed save can still be there only if the pause line before it said "root slot write in doubt". After "unwind reload failed" it is not there. In every combination above the second Enter is still clean.

**(ii) Who held the controller. My own answer, from the code and the record alone** (written and committed before the comparison below, but the message that says "the USB poll" had already reached me, so it is not a blind confirmation). *Nobody had to hold it for a second.* One short collision explains all three:
1. A save meets a refused claim. Its undo must read the disk at once, meets the same holder, and is refused too: the volume closes (`libs/fs/unafs/src/fs.rs:5757-5769`).
2. From then on every write is refused at the volume's own gate, without asking the disk (`:1883-1897`), and that refusal is counted as a restart like any other (`fs/unafs.rs:1008,8347`). Eight of them, one timer tick apart (`:1089`), are over in about ten milliseconds.
3. The disk is asked again after 1 second (`:8131,8302`). "Open again ONE second later" is that timer, not the moment a holder let go.

So the first loser met a holder; the other two most likely met the closed gate. "EXHAUSTED" does not mean "the disk was busy eight times".
**Which holder:** it must be one without the "I am running" mark, since a marked one is waited for up to 10 ms. While only the form is up, the code has one that comes round all the time: **the main USB pass** (task `usb-pump`, about every millisecond, `main.rs:5933`). It takes the controller unmarked and can be switched out while it has it. The record fits: its one refusal line per boot says `holder-preemptible` after 79 to 221 microseconds, which is this kind and not a long transfer (that would read `masked-timeout(10ms)`). That line is printed once per boot, so it does not prove who it was at the pause. Not the holder: the log's flush (a loser), the name index (starts at login, `fs/nameindex.rs:38`). Font, wallpaper and program reads carry the mark; they could do it only by a piece longer than 10 ms.

**(iii) Same defect; the decided cure closes it; the form still needs three small things of its own.**
1. Its message throws the reason away and both passwords are cleared (`users.rs:3291`, `video/login.rs:1179-1180`). For a busy disk it should try again by itself, or say "The disk is busy. Try again." and keep the fields.
2. The empty `USERS.NEW` of (i). The cure makes it rarer; a power cut still makes it.
3. The account's save is six or more saves, so it can fail between any two. One transaction for all of it would remove 2 as well.

**Beside it: the storage builder's run says THE USB POLL. The code agrees, READ, with one distinction.** There are two polls of the stick's controller, each about once a millisecond:

| Poll | How long it holds | Can it refuse a save? |
|---|---|---|
| the main USB pass, `usb-pump` (`main.rs:5933-5945`) | usually well under 0.1 ms, by the constants; as long as it is switched out if that happens while it holds; up to seconds while a USB device is being set up in the same pass | **yes, at once: it has no mark** |
| `xhci-poll` (`drivers/xhci/mod.rs:17845`) | at most 6 events, about 0.05 ms by the driver's own estimate (`:19490-19493`), then lets go and may take it again | meant not to: it is marked, and is waited for. **But there is a gap:** it takes the controller first and marks itself a few steps later (`drivers/block.rs:4358-4361`). A save that looks in between sees "held, no mark" and is refused at once, also as `holder-preemptible` (`:4397-4400`) |

A save claims the controller again for each disk command, so a short but constant poll hits it often: that fits many restarts per boot and few saves made on a busy stick. The gap is new, and every marked holder has it, the installer's reads too. The refusal line cannot tell the two polls apart; the task's name on it would. **So yes: the form's failure is the same defect as the pause.**

**Do the cure's numbers fit? (The cure itself I have not seen.)**
- **6 s:** far longer than either poll and than the installer's hold on a healthy stick (1-2 ms a piece by the tree's own figure, `block.rs:4328-4329`). It is NOT longer than the longest hold on a failing one: one transfer stage alone may take 6 s, plus recovery (`xhci/mod.rs:1178-1184`). That is acceptable only because "never sent is no doubt": the save then says busy and nothing is closed.
- **100 ms for the drawing task:** does not touch the form in the normal case. It saves on its own task, `login-submit`, on another core (`video/login.rs:2610-2628`), so it gets the 6 s; the form waits past its own 15 s once the save has begun (`:2472-2475`). Only without a second core, or without a window, does it save on the task that called it; 100 ms is then enough for a poll or a healthy transfer, not for a stick in recovery.
