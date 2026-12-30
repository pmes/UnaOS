# Review of 1cc41f1c5..68cce61cf (exec-heapsize round 3)

By reading, by sha. I built and ran nothing of the project. I read the builder's logs in `exec/scratch/heapsize/` and old Pi captures. I ran two awk lines over the builder's saved serial logs (H22). Findings go on from H20. Paths are relative to `unaos/crates/kernel/src/` unless they start with `unaos/` or `docs/`.

## Verdict

| Question | Answer |
|---|---|
| May 68cce61cf be pushed? | **Yes.** |
| May it be merged into the real-machine tree, knob off? | **Yes.** With both knobs off, the kernel code that runs is the same as at 1cc41f1c5. |
| May the PROBE card be built from it and handed over with `metal.md` as it stands? | **Not with this `metal.md`.** The code may stay as it is. Fix H21, H22 and H23 first; all three are text. H24 is one QEMU run I advise before the owner's time is used. |

## Findings

### H21. MEDIUM, blocks the hand-over. Ten minutes of use cannot give the lines the table asks for
- `metal.md:68` says: go on for ten minutes after you made the account. `metal.md:102` wants the last line **and at least ten lines before it**, all with `user=1 usb=1 net=1`. That is eleven lines.
- **Case.** The owner follows the guide exactly. Ten minutes give about ten lines with `user=1`. Row 2 of the table ("fewer than ten such lines") then says "boot again".
- `docs/dev/OS/pi-queue.md:65` says "the last ten", so the two texts differ.
- **Fix.** Step 6: "Go on for **fifteen minutes** after you made the account." Table: "the last ten lines all say `UNCHANGED … user=1 usb=1 net=1`".

### H22. MEDIUM, blocks the hand-over. On a second boot the read command can show the first boot's answer
- `metal.md:94` takes the last `readback` line of the whole capture. The bench's `pi.log` is only ever added to. The guide itself asks for a second boot in several cases.
- **Case.** Boot 1 ends `UNCHANGED`. Boot 2 stops before its first readback, which may be the very fault we look for. The command prints boot 1's `UNCHANGED`. The words "read only the last one" (`metal.md:81`) do not help, because the command does not do that.
- I tried it on two saved logs joined, the second cut off before its first readback: the guide's command printed the older boot's line. The command below printed `NO READBACK IN THE LAST BOOT`.
- **Fix.** Use this instead. It prints every readback of the last boot only, so the ten lines can be counted too:

      awk 'index($0,"[heapprobe] image end="){n=0} index($0,"[heapprobe] readback"){a[n++]=$0} END{for(i=0;i<n;i++)print a[i]; if(!n)print "NO READBACK IN THE LAST BOOT"}' <the capture>

  It relies on the second boot reaching its first probe line. A new capture file for each boot is safer still.

### H23. MEDIUM, blocks the hand-over. The guide does not say how to capture serial
- `metal.md:63` says "Check that the serial capture is running". It gives no command, no file name and no sign to look for. Sections 3 and 4 say `<the capture>`.
- **Case.** The bench's `pi.log` was last written on 15 September. An earlier boot was lost because nobody saw that the capture had stopped (`~/unaos-bench/tools/pi-butler-watch.sh`, its header). This boot leaves its answer only on serial.
- **Fix.** The seat starts the capture and writes the real path into the guide. Add after switch-on: "Within a minute, `tail -f <path>` must show new lines. If it does not, switch off and tell the seat."

### H24. MEDIUM, advice before the boot. This exact set of features has never run anywhere
- The README says so: the card file was "built and never booted". The QEMU probe runs had no `login`, so `user=0` was never seen, and no USB controller or lease.
- The heap had about 5.7 MB free at the desktop in QEMU. The card adds login, network, USB, V3D and more programs.
- **Case.** The board runs out of heap at the account form. The one attended boot gives no answer.
- **Fix.** One QEMU run with the knobs of `image-line-pi.env` plus `UNAOS_HEAPPROBE=1`, as far as the account form, reading `free_kb=` on the `at=desktop` line. It is no risk to the board, so I do not make it a condition.

### H25. LOW. The pointer will stand still for a moment each minute, and the guide does not say so
- See section 1: I estimate about 0.4 to 1 second.
- **Fix.** Add to step 5: "Once a minute the pointer may stand still for about a second. That is the test reading memory."

### H26. LOW. `usb=0` can appear for one minute though the keyboard is in use
- `arch/aarch64/piusb.rs:2738` waits up to 50 ms for the USB controller while spinning on the render core. If another task holds it that long, the answer is no. The render task has a higher priority than ordinary tasks, so a holder on the same core cannot let go meanwhile.
- **Harm.** One false `WEAK` line breaks "ten in a row". It errs on the safe side.
- **Fix in the guide.** "One single `usb=0` between lines with `usb=1` does not matter."

### H27. LOW. `user=1` does not always mean that somebody logged in
- It is `boot::services_up()` (`heapprobe.rs:150`, `boot.rs:98`). It is also true when no accounts store was found and the desktop started without one (`fs/users.rs:3201`). It stays true after a log-out.
- On this card the owner sees the account form, so he will know. No change needed for this boot.

### H28. LOW. Late readbacks come in a bunch
- `heapprobe.rs:113` counts from the desktop, not from the last readback. If the render task was held up for four minutes, four readbacks follow at once, and each counts as a minute.
- `since_desktop_s=` shows it. **Fix in the guide:** "`since_desktop_s=` must rise by about 60 from line to line."

### H29. LOW. A stale card file survives a build that is refused early
- `unaos/arroyo:13228` deletes the old card file inside `kernel8()`. A refusal at the head of the script, such as the one for `UNAOS_HEAPGROW=1`, stops before that.
- **Case.** An old probe card file stays, passes the paste block, and gets the name of today's commit.
- **Fix.** Join the build line and the paste block with `&&`, or say: "Go on only if this build itself printed the `card check` line." The guide should also name the commit to build and ask for a clean tree.

### H30. LOW. What is left of the ways round GATE-HEAPGROW
- The gate holds the `grows` line and the calls written `pick(&s.`. It does not hold the body of `pick` (`frames.rs:760`). A change of `held { &[48] }` there would let every board grow, and the gate would stay green. `tests frames` (`window_leg`) would turn red on that, in QEMU.
- Files outside the repo are not read. See H18 in section 5.

### H31. LOW. `docs/env-knobs.md:5400,5408` still name `UnaOS-pi4-baremetal.img`
`kernel8` now deletes that name and nothing writes it.

## 1. The readback every minute

- **What runs it.** The render task, in its paced pass (`main.rs:5607`, `frames.rs:837`). No timer interrupt and no task of its own. It runs on the first extra core. USB and input run on the last one (`main.rs:1428` and the spawns below it).
- **Locks.** None during the scan. Interrupts stay on. After the scan it holds the USB controller for a moment and the network device for a moment (it waits up to 50 ms and 200 ms).
- **How long.** Two looks at 208 MiB: 416 MiB read, 55 million words checked, 3.4 million cache lines dropped. My estimate is about 0.4 s at 1.5 GHz and up to about 1 s at 600 MHz. `config.txt` sets no clock, and I do not know which one the firmware leaves. Nobody has measured it.
- **What stops meanwhile.** Drawing and the pointer. USB goes on. If the event queue (64 places) fills, the input task waits and goes on afterwards. That is short enough for a measuring boot. I found no watchdog on the Pi that acts on such a pause; the two-second one is for x86 only.
- **Can it halt the board?** I found no way. It allocates nothing and reads only mapped RAM.
- **Can it be the stray writer?** No. After the fill it only reads and drops cache lines. The pages are whole, so no neighbour's line is dropped.

**The words on the line**

| Word | By reading |
|---|---|
| `user` | See H27. False until the account is made |
| `usb` | Asked at each readback: a keyboard or mouse set up, or a stick that gave its first block. Unplugging clears it |
| `net` | The cable is asked at each readback. The lease is remembered from the start of the network |
| `WEAK` | Names each of the three that is missing. Right |
| `CHANGED` | The first address, value, count and readback number are kept and printed on every later line (`heapprobe.rs:145`, `:163`) |

**`OURS`: can it hide a stray write?** No, by reading.
- The first look goes through the cache, then the page is dropped, then the second look reads RAM. A word wrong in RAM is always `CHANGED`. `OURS` is only for a word that was wrong in the cache and right in RAM.
- A device or the firmware writes RAM, so its write is seen in the second look. To be called `OURS` it would have to put the right value back between the two looks.
- `CHANGED` wins over `OURS` on the line. And `OURS` also says the heap must not grow, so a wrong label could not lead to a go-ahead.
- `OURS` has never been seen to fire. QEMU has no cache.

## 2. The range and safety at this tip

- No executed change in how the range is taken. In `frames.rs` only the `grows` line (`:793`) changed; the rest is comments.
- The range is cut from the pool's list (`:676`) before the pool is published. The fill (`:925`) runs right after that, before the first allocation and before the other cores start.
- Nothing gives the range back, so it stays out for the whole run.
- With the probe built in, the heap is held at 48 MiB even if both knobs are set.

## 3. The card check

- `k8_card_check` (`unaos/arroyo:12186`) uses `LC_ALL=C grep -a -o -F` on the finished image, as the house rule asks. It looks for **strings that the kernel prints**. It does not read a feature banner; the task's wording differs there.

| Field | String | Meaning |
|---|---|---|
| `heapgrow=0` | `[heap] heapgrow image` | The big-heap feature is not in the kernel |
| `heapprobe=2` | `[heapprobe] mailbox` | The probe is in. Two, because two print lines hold it |
| `control=1` | `[heap] source=` | The file was readable and holds this kernel |

- **Can a string be there without the feature?** Both feature strings stand behind their own `cfg`, so they are absent when the feature is off. The source copy on the card is compressed, so its text does not count.
- **PASS on a wrong image.** PASS does not ask for the probe: an ordinary card gives `heapprobe=0 … PASS`. The guide says "not 0", and the paste block tests it again before `cp`. That is enough.
- **Test and card files** now have different names. A mix-up needs somebody to type the test name by hand, and the paste block would then print STOP.

## 4. `metal.md` as the owner reads it

| Place | Problem | Better wording |
|---|---|---|
| Section 2, flash command | `<stamp>-<git7>` is left for the owner to fill in | The seat writes the full file name there |
| 3.1 | Good: what to plug in and when | Add: "The serial probe goes to the computer that records." |
| 3.2 | H23 | See H23 |
| 3.3 "until that stops" | He cannot know when | "Do nothing until you see **Create your administrator account**." |
| 3.5 "Open nothing" | A window may open by itself: the card line carries the 3D demo and a shell window. Lines 9-10 say only that no *test* windows open | "If a window opens by itself, leave it." Also H25 |
| 3.6 | H21 | "fifteen minutes" |
| 3.7 "Switch off" | Does not say how | "Pull the power. The card may be left in any state; it is not kept." |
| After section 3 | Nothing says what the card is good for afterwards | "Do not use this card for anything else. Write a normal image before the next use." |
| 4, read command | H22 | The command in H22 |
| 4, `CHANGED` | "Keep the capture" only | "Stop. Switch off. Send the line and the capture to the seat." |
| "What UNCHANGED does not say" | The boot is now almost idle, by design, because the heap is small | Add: "It does not cover copying from a stick or heavy network use." |

- **Safe within 48 MiB:** yes, as far as the guide can make it. It asks him to open nothing. See H24.
- **Nothing asks him to install from this card or to trust it.**
- **The erase step** is plain: it shows size and label first, and says that the tool does not check.
- **The outcomes** are clear apart from H21. `CHANGED`, `OURS`, `SKIP` and "no line" are all right by the code.

### The guide's opening lines, as they stand

> # The one measuring boot of the Pi 4 (HEAPPROBE, LEDGER SR10721)
>
> **The question.** The kernel heap has 48 MiB, from 32 to 80 MiB. We want to give it 256 MiB, from 32 to 288 MiB. Does the firmware, or a device, write in the 208 MiB it would newly take? QEMU cannot answer this. One boot of the real board can.
>
> **What the boot does.** It prints what the firmware says about memory. It fills the free part of that range with a pattern. From the desktop on it reads the range back every minute and prints one numbered line each time, for as long as the board is on. The last line is the strongest. The heap stays at 48 MiB. Programs have 192 MiB less than usual on this boot. The card carries no list of typed tests, so no test windows open by themselves after the desktop; the tests built into the kernel still draw on the screen before it.
>
> **What can go wrong.** If the firmware does use that memory, the pattern overwrites it, and the board may stop or lose its picture. That is an answer too: keep the capture and switch off. The probe writes nothing to the card. The rest of the image does write to it (logs, settings), as every image does.

### The guide's "what to read", as it stands (H21 and H22 not yet fixed)

> Then the answer: the **last** line that starts `[heapprobe] readback`.
>
>     awk 'index($0,"[heapprobe] readback")' <the capture> | tail -1
>
> The number after `readback` counts the minutes. `since_desktop_s=` is the time since the desktop was armed. `user=1` means somebody had logged in, `usb=1` that a keyboard, a mouse or a stick was in use, `net=1` that the cable was in and a router had given an address. Those three are only what was true at that readback, so look at the earlier lines too.
>
> | Last line | What it means | What next |
> |---|---|---|
> | `UNCHANGED … user=1 usb=1 net=1`, and at least ten lines in a row before it say the same | No write was seen in that time, with a person logged in, a USB device in use and a network address leased. | The heap may grow, by a seat order (QUEUE HEAPMETAL). |
> | `UNCHANGED … WEAK: …`, or fewer than ten such lines | No write was seen, but something was not running, and the line names it; or the time was short. | Fix it, and boot again. |
> | `CHANGED first=… words=… at_readback=…` | The memory itself changed: the firmware, a device, or a fault of our own that had already reached memory. `first=`, `words=`, `want=` and `got=` are from the readback that first saw it (`at_readback=`) and stay in every later line. `now_words=` and `now_last=` are from this readback. `WEAK` does not matter here. | The heap must not grow over that address. Keep the capture. |
> | `OURS first=… words=…` | One of our own cores wrote there, and the write was still in its cache: a fault of our own, not the firmware. | The heap must not grow yet. Keep the capture. |
> | `SKIP` | Nothing was free to fill. | No answer. Tell the seat. |
> | no `readback` line | The board stopped, or was switched off too early. | No answer, unless it stopped by itself: then the last line matters. |

## 5. H12 to H20

| | State | Where |
|---|---|---|
| H12 | Closed. Growth needs the feature, no probe, the mailbox figure and no DTB, all at once. A real Pi with no DTB and a test image would still grow; the text says so | `frames.rs:793` |
| H13 | Closed. Two file names, old file deleted, new file checked. Rest: H29 | `unaos/arroyo:13227-13228`, `:13433` |
| H14 | Closed in the code: a readback each minute, and `user` from the real login. The guide's count is off (H21) | `heapprobe.rs:113`, `:150` |
| H15 | Closed. "Open nothing" | `metal.md` section 3 |
| H16 | Closed | `metal.md` section 4, `frames.rs:846` |
| H17 | Closed by the two looks | `heapprobe.rs:121-140` |
| H18 | Closed as far as a text reader can. Rest: H30 | `unaos/scripts/heapgrow-check.py` |
| H19 | Closed. Only `1` arms; any other value is silently off | `unaos/arroyo:213-216` |
| H20 | Closed | README, the six-run table |

**`~/unaos-bench` without a gate.** That is the bench folder outside the repo: the staging and flashing tools, staged images and captures. The tools compare an image with its MANIFEST line and do not look inside it. It matters little: the paste block checks the file before it goes there, and a test image on a board that passes a DTB stays at 48 MiB.

## 6. The kernel wall

Three lines changed in `unaos/scripts/kernelwall.registry`:

| Line | Change | Right? |
|---|---|---|
| `mitem boot.rs::services_up kernel` | New | Yes, see below |
| `file frames.rs` | 24359 to 24382, SR10728 | Yes. 23 bytes, the longer `grows` line |
| `file heapprobe.rs` | 4084 to 4574, SR10729 | Yes. The minute loop, the kept change, the second look |

- **`services_up`** answers one question: may device services start yet? It reads the boot phase and two time stamps, and changes nothing. The phase does depend on whether a user has logged in, but the function names no app and calls no app code. `services_gate`, already listed as `kernel`, is the same question plus a printed line. The frozen seed already shows three kernel files that call `services_up`. The row is right.
- No ceiling, `raise` row, seed or rule of the gate changed. The builder's `gates3.out` says `red=0`; the older `kw.log` with `red=2` is from before the two size rows.

## 7. Orin, x86 and the guarded files

- The delta touches four kernel files: `Cargo.toml` (comments), `piusb.rs`, `frames.rs` and `heapprobe.rs`. The changed code is behind `heapprobe` or the Pi's `baremetal`. The Orin and x86 run nothing new.
- In `arroyo` they meet only the new line that blanks a `UNAOS_HEAPGROW` other than `1`.
- `player.rs`, `keymap.rs`, the una-abi crate, `xhci/mod.rs`, quartzite, bandy and `video/text.rs` are not in the delta.

## Not read

- `LAWS.md`, `PLAYBOOK.md`, and the Pi firmware's and QEMU's sources.
- `kernelwall-check` itself, and the full serial logs: only the lines named here.
- `install_pi`, beyond its verb line, and `mbench.py`.
- The compiled readback loop. The times in section 1 are arithmetic, not measurement.
- The V3D, SD and network drivers' own buffers. The last review took from comments that they lie in the heap, and I did not trace them.
- Whether the 3D demo or the shell window really opens before or after the account form on this card.
